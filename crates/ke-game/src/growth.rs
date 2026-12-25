//! Experience, and the levels that it brings.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_rules::{ClassId, Companion, FeatId, Joining, Sheet, mentored_experience};
use ke_script::{Action, Text};

use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::event::Signal;
use crate::faction::{ENEMY, PLAYER};
use crate::globals::Global;
use crate::messages;
use crate::object::{Object, by_rules};
use crate::party;
use crate::party::summary::{self, News};
use crate::script::{Ctx, Table};
use crate::world::World;

/// Gives experience to everybody who travels with the player, and tells him.
pub fn distribute(world: &mut World, content: &Content, amount: i32) {
    const GAINED: u32 = 42_438;
    share_out(world, content, amount);
    if amount > 0 {
        messages::tell(world, content, world.party.player, GAINED, &[&amount.to_string()]);
    }
}

/// Gives the companions their shares first, in the order in which they joined, and then the player's character
/// (K1 0x005653a0, K2 0x005fe0c0).
fn share_out(world: &mut World, content: &Content, amount: i32) {
    let Some(amount) = u32::try_from(amount).ok().filter(|amount| *amount > 0) else { return };
    let party = &mut world.party;
    party.experience = party.experience.wrapping_add(amount);
    let companions = party.joined().iter().map(|companion| party.companions[usize::from(*companion)].object);
    let companions: Vec<ObjectId> = companions.collect();
    let amount = match content.game() {
        Game::K1 => amount,
        Game::K2 => mentored_experience(amount, mentor_level(world, content, &companions)),
    };
    for id in companions {
        receive(world, content, id, amount);
        if world.party.auto_level_up {
            level_up_by_itself(world, content, id);
        }
    }
    receive(world, content, world.party.player, amount);
}

/// The level of the first companion who teaches the others, or 0.
fn mentor_level(world: &World, content: &Content, companions: &[ObjectId]) -> u8 {
    let teaches = |id: &&ObjectId| by_rules(world, content, **id, |it| it.has_feat(FeatId::MENTOR)).unwrap_or(false);
    let mentor = companions.iter().find(teaches).and_then(|id| world.objects.get(*id)?.creature());
    mentor.map_or(0, |mentor| mentor.sheet.level())
}

/// Gives a creature its part of some experience (K1 0x004ef930, K2 0x0058a9f0).
pub(crate) fn receive(world: &mut World, content: &Content, id: ObjectId, amount: u32) {
    /// Two creatures of K2 that never learn anything.
    const UNTEACHABLE: [&[u8]; 2] = [b"204_b4d4", b"remote"];
    let companion = world.party.companion_of(id);
    let Some(object) = world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    if content.game() == Game::K2 && UNTEACHABLE.contains(&object.tag().as_bytes()) {
        return;
    }
    let share = content.rules().map_or(amount, |rules| rules.experience_share(amount, companion));
    let (total, made_by_player) = (creature.sheet.experience.wrapping_add(share), creature.membership.made_by_player);
    set_experience(world, content, id, total);
    if content.game() == Game::K2 && made_by_player {
        let level = possible_level(world, content, id);
        world.globals.set("G_PC_LEVEL", Global::Number(level as i8));
    }
}

/// Counts the experience of a companion from the day on which the player meets it.
pub(crate) fn welcome(world: &mut World, content: &Content, companion: u8, id: ObjectId) {
    let party = world.party.experience;
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let Some(rules) = content.rules() else { return };
    let Joining { received, brought } = rules.joining(companion, creature.sheet.level(), party);
    creature.membership.brought_experience = brought;
    receive(world, content, id, received);
}

/// Gives a companion what it has missed since it came into the world last (K1 0x00565130, K2 0x005fd480).
pub(crate) fn catch_up(world: &mut World, content: &Content, companion: u8, id: ObjectId) {
    let creature = world.objects.get(id).and_then(Object::creature);
    let (Some(creature), Some(rules)) = (creature, content.rules()) else { return };
    let gained = creature.sheet.experience.wrapping_sub(creature.membership.brought_experience) as i32;
    let missed = rules.missed_experience(companion, world.party.experience, gained);
    if missed > 0 {
        receive(world, content, id, missed);
        if world.party.auto_level_up {
            level_up_by_itself(world, content, id);
        }
    }
}

/// The level that a creature has the experience for.
fn possible_level(world: &World, content: &Content, id: ObjectId) -> u8 {
    let sheet = world.objects.get(id).and_then(Object::creature).map(|creature| &creature.sheet);
    let (Some(sheet), Some(rules)) = (sheet, content.rules()) else { return 0 };
    let is_missing = |level: &u8| sheet.experience < rules.experience_after(*level);
    (sheet.level()..rules.max_level()).find(is_missing).unwrap_or(rules.max_level())
}

/// Gives a creature so much experience. It never loses any (K1 0x005af480).
fn set_experience(world: &mut World, content: &Content, id: ObjectId, experience: u32) {
    const READY_FOR_LEVEL: u32 = 1438;
    let could = can_level_up(world, content, id);
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    if experience < creature.sheet.experience {
        return;
    }
    creature.sheet.experience = experience;
    if !could && can_level_up(world, content, id) {
        messages::tell(world, content, id, READY_FOR_LEVEL, &[]);
        if world.party.contains(id) {
            summary::note_after_step(world, News::LevelUp);
        }
    }
}

/// Whether a creature can take another level now. The fallen can't (K1 0x005a6810).
pub fn can_level_up(world: &World, content: &Content, id: ObjectId) -> bool {
    let sheet = world.objects.get(id).and_then(Object::creature).map(|creature| &creature.sheet);
    let (Some(sheet), Some(rules)) = (sheet, content.rules()) else { return false };
    rules.can_level_up(sheet) && !world.is_dead(id) && !combat::is_down(world, id)
}

/// Lets a creature take every level that it has the experience for, with the choices that the game recommends
/// (K1 0x005b27e0, K2 0x006bedf0).
pub fn level_up_by_itself(world: &mut World, content: &Content, id: ObjectId) {
    if !can_level_up(world, content, id) {
        return;
    }
    let Some(object) = world.objects.get(id) else { return };
    let force_points = object.creature().map_or(0, |creature| creature.force_points);
    let who = match content.game() {
        Game::K1 => None,
        Game::K2 => Companion::from_tag(&object.tag().to_string()),
    };
    let sheet = by_rules(world, content, id, |creature| creature.level_up_by_itself(force_points, who));
    if let Some(sheet) = sheet {
        take_level(world, content, id, sheet);
    }
}

/// Gives a creature the sheet with its new level. Its hit points are full again, and it gets as many Force points as it can
/// have more now. The module hears of it when it is the player's character (K1 0x005af950, 0x005aabf0).
pub fn take_level(world: &mut World, content: &Content, id: ObjectId, sheet: Sheet) {
    let most = |world: &World| by_rules(world, content, id, |it| (it.max_hit_points(), it.max_force_points()));
    let Some((_, force_before)) = most(world) else { return };
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let levels = sheet.level().saturating_sub(creature.sheet.level());
    let has_new_class = sheet.classes.len() != creature.sheet.classes.len();
    creature.sheet = sheet;
    if has_new_class {
        effect::settle(world, content, id);
    }
    let Some((hits, force)) = most(world) else { return };
    let Some(object) = world.objects.get_mut(id) else { return };
    (object.max_hit_points, object.hit_points) = (hits, hits);
    if let Some(creature) = object.creature_mut() {
        creature.force_points += force - force_before;
    }
    if content.game() == Game::K2 && world.party.companion_of(id).is_some() {
        party::follow_player(world, content, id);
    }
    if world.party.player == id {
        for _ in 0..levels {
            world.events.signal(world.clock.now(), id, world.module.object, Signal::PlayerLevelUp(id));
        }
    }
}

/// Gives the experience for a creature that has died, unless it was on the player's side. This comes before its death
/// changes its faction (K1 0x004fb1e0, 0x004f19e0, K2 0x00575600). Gives back how much it was, if it counts.
pub(crate) fn reward_kill(world: &mut World, content: &Content, victim: ObjectId) -> Option<i32> {
    if world.party.player == victim || world.party.contains(victim) {
        return None;
    }
    let player = world.objects.get(world.party.player)?.creature()?;
    let dead = world.objects.get(victim)?;
    let (rules, rating) = (content.rules()?, dead.creature()?.challenge_rating);
    if world.factions.standing(dead.faction, PLAYER) > ENEMY {
        return None;
    }
    let companions = world.party.joined().len() as u8;
    let experience = rules.kill_experience(player.sheet.experience, rating, companions) as i32;
    share_out(world, content, experience);
    Some(experience)
}

/// Gives the party a part of the experience for a plot, in percent and rounded up (K1 0x00566600, 0x005666e0,
/// K2 0x005fdea0). The plot is a row of `plot.2da`.
pub fn give_plot_experience(world: &mut World, content: &Content, plot: usize, percentage: i32) {
    let table = content.table("plot");
    let whole = table.and_then(|table| table.int(plot, table.column("XP"))).unwrap_or(0);
    let hundredths = whole.wrapping_mul(percentage);
    if hundredths > 0 {
        let amount = hundredths.unsigned_abs().div_ceil(100) as i32;
        distribute(world, content, amount);
        summary::note(world, News::Experience(amount));
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetXP, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let creature = ctx.world.objects.get(creature).and_then(Object::creature);
        creature.map_or(0, |creature| creature.sheet.experience as i32)
    });
    table.add(Action::SetXP, |ctx: &mut Ctx<'_>, creature: ObjectId, experience: i32| {
        if let Ok(experience) = u32::try_from(experience) {
            set_experience(ctx.world, ctx.content, creature, experience);
        }
    });
    table.add(Action::GiveXPToCreature, give_xp_to_creature);
    table.add(Action::GivePlotXP, |ctx: &mut Ctx<'_>, plot: Text, percentage: i32| {
        let row = ctx.content.table("plot").and_then(|table| table.row(&plot.to_string()));
        if let Some(row) = row {
            give_plot_experience(ctx.world, ctx.content, row, percentage);
        }
    });
    table.add(Action::AddMultiClass, add_multi_class);
    table.add(Action::GetPCLevellingUp, |ctx: &mut Ctx<'_>| {
        let module = ctx.world.objects.get(ctx.world.module.object);
        module.map_or(ObjectId::INVALID, |module| module.last.levelling)
    });
}

/// Whichever creature it names, the whole party gets the experience (K1 0x0053e750, K2 0x0068ae60).
fn give_xp_to_creature(ctx: &mut Ctx<'_>, creature: ObjectId, amount: i32) {
    if amount <= 0 || ctx.world.objects.get(creature).and_then(Object::creature).is_none() {
        return;
    }
    if ctx.world.party.contains(creature) {
        summary::note(ctx.world, News::Experience(amount));
    }
    distribute(ctx.world, ctx.content, amount);
}

/// Adds a class, with the experience for its first level. K1 gives that to the whole party, and K2, too, when the class is
/// for the character that the player made (K1 0x0052ddc0, K2 0x0066c7a0).
fn add_multi_class(ctx: &mut Ctx<'_>, class: i32, id: ObjectId) {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(rules) = content.rules() else { return };
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let experience = rules.add_class(&mut creature.sheet, ClassId(class as u8));
    effect::settle(world, content, id);
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    if content.game() == Game::K1 || creature.membership.made_by_player {
        return distribute(world, content, experience as i32);
    }
    creature.membership.brought_experience += experience;
    let total = creature.sheet.experience + experience;
    set_experience(world, content, id, total);
    if world.party.auto_level_up {
        level_up_by_itself(world, content, id);
    }
}
