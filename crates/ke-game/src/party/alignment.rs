//! Where creatures stand between light and dark, and how the companions of K2 follow the player.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_rules::Alignment;
use ke_script::Action;

use super::known;
use super::summary::{self, News};
use crate::content::Content;
use crate::effect;
use crate::globals::Global;
use crate::messages;
use crate::object::{Creature, Object, by_rules};
use crate::script::{Ctx, Table};
use crate::world::World;

/// The number of the campaign in which K2 keeps the alignment of the player's character.
const PLAYER: &str = "G_PC_Align_Val";

pub(crate) fn register(table: &mut Table) {
    // Nobody has an alignment but creatures (K1 0x005364f0).
    table.add(Action::GetGoodEvilValue, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx.world, creature).map_or(-1, |creature| creature.sheet.alignment.value())
    });
    table.add(Action::GetAlignmentGoodEvil, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx.world, creature).map_or(-1, |creature| creature.sheet.alignment.group() as i32)
    });
    table.add(Action::AdjustAlignment, adjust_alignment);
    table.add(Action::SetGoodEvilValue, |ctx: &mut Ctx<'_>, creature: ObjectId, value: i32| {
        change(ctx.world, creature, |creature| creature.sheet.alignment = Alignment::new(value));
        // K2 forgets what comes with being as light or as dark as one can be (K1 0x00547be0, K2 0x006993b0).
        if ctx.content.game() == Game::K1 {
            effect::settle(ctx.world, ctx.content, creature);
        }
    });
    table.k2(Action::GetInfluence, |ctx: &mut Ctx<'_>, number: i32| {
        known(ctx, number).map_or(0, |companion| ctx.world.party.companions[usize::from(companion)].influence)
    });
    table.k2(Action::SetInfluence, set_influence);
    table.k2(Action::ModifyInfluence, modify_influence);
}

fn of(world: &World, id: ObjectId) -> Option<&Creature> {
    world.objects.get(id)?.creature()
}

/// Moves a creature to a side: 1 to the middle and no farther, 2 to the light, 3 to the dark (K1 0x0052dfe0, K2 0x0066cb50).
///
/// `alone` is K2's: the companions don't follow, and nobody hears of it.
fn adjust_alignment(ctx: &mut Ctx<'_>, id: ObjectId, side: i32, amount: i32, alone: Option<bool>) {
    let Some(creature) = of(ctx.world, id) else { return };
    let to_middle = 50 - creature.sheet.alignment.value();
    let shift = match side {
        1 if to_middle >= 0 => amount.min(to_middle),
        1 => amount.wrapping_neg().max(to_middle),
        2 => amount,
        3 => amount.wrapping_neg(),
        _ => 0,
    };
    let (shift, is_alone, in_party) = (i32::from(shift as i16), alone == Some(true), ctx.world.party.contains(id));
    match ctx.content.game() {
        Game::K1 => {
            change(ctx.world, id, |creature| creature.sheet.alignment = creature.sheet.alignment.shifted(shift))
        }
        Game::K2 => shift_k2(ctx.world, ctx.content, id, shift, is_alone),
    }
    effect::settle(ctx.world, ctx.content, id);
    if is_alone {
        return;
    }
    // On the way to the middle the line names the side that it goes to.
    let (towards, steps) =
        if side == 1 { (if to_middle >= 0 { 2 } else { 3 }, amount.wrapping_abs()) } else { (side, amount) };
    tell(ctx, id, towards, steps);
    if shift != 0 && in_party {
        summary::note(ctx.world, News::Alignment(shift));
    }
}

/// Tells the player how far somebody goes to a side (K1 0x005fcd10).
fn tell(ctx: &mut Ctx<'_>, id: ObjectId, side: i32, steps: i32) {
    const LINE: u32 = 1471;
    let steps = match steps {
        10.. => 41_921,
        5..=9 => 41_922,
        _ => 41_923,
    };
    let side = if side == 2 { 41_924 } else { 41_925 };
    let [steps, side] = [steps, side].map(|number| messages::words(ctx.world, ctx.content, number));
    messages::tell(ctx.world, ctx.content, id, LINE, &[&steps, &side]);
}

fn change(world: &mut World, id: ObjectId, change: impl FnOnce(&mut Creature)) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        change(creature);
    }
}

/// In K2 the companions follow the character that the player made. When a companion is moved itself, that changes what it would
/// be without the player (K2 0x006ad400).
fn shift_k2(world: &mut World, content: &Content, id: ObjectId, shift: i32, is_alone: bool) {
    let Some(creature) = of(world, id) else { return };
    if creature.membership.made_by_player {
        let alignment = creature.sheet.alignment.shifted(shift);
        change(world, id, |creature| creature.sheet.alignment = alignment);
        if !is_alone {
            let (total, amount) = if shift < 0 { ("G_PC_Dark_Total", -shift) } else { ("G_PC_Light_Total", shift) };
            let before = number(world, total);
            world.globals.set(total, Global::Number(before.saturating_add(amount).min(127) as i8));
            world.globals.set(PLAYER, Global::Number(alignment.value() as i8));
            for companion in world.party.companions.clone().map(|companion| companion.object) {
                follow_player(world, content, companion);
            }
        }
    } else if world.party.contains(id) {
        change(world, id, |creature| {
            creature.membership.own_alignment = creature.membership.own_alignment.shifted(shift);
        });
        follow_player(world, content, id);
    } else {
        change(world, id, |creature| creature.sheet.alignment = creature.sheet.alignment.shifted(shift));
    }
}

/// Notes where the player's character of K2 stands, for the companions who follow it.
pub(crate) fn note_alignment(world: &mut World, alignment: u8) {
    world.globals.set(PLAYER, Global::Number(alignment as i8));
}

fn number(world: &World, name: &str) -> i32 {
    if let Some(Global::Number(number)) = world.globals.get(name) { i32::from(*number) } else { 0 }
}

/// Puts a companion of K2 where its bond to the player draws it (K2 0x0056ae40). The bond is found by its tag. Kreia never
/// changes, and nobody else has one.
pub(crate) fn follow_player(world: &mut World, content: &Content, id: ObjectId) {
    /// The tags of the companions, by their numbers.
    const TAGS: [&str; 12] = [
        "atton",
        "baodur",
        "mand",
        "g0t0",
        "handmaiden",
        "hk47",
        "kreia",
        "mira",
        "t3m4",
        "visasmarr",
        "hanharr",
        "disciple",
    ];
    let Some(object) = world.objects.get(id) else { return };
    let (tag, Some(creature)) = (object.tag().to_string(), object.creature()) else { return };
    let own = creature.membership.own_alignment;
    if tag == "kreia" {
        return change(world, id, |creature| creature.sheet.alignment = own);
    }
    let Some(table) = content.table("influence") else { return };
    let names = table.column("tag");
    let row = (0..table.rows()).find(|row| table.text(*row, names).is_some_and(|name| name.eq_ignore_ascii_case(&tag)));
    let (Some(row), Some(companion)) = (row, TAGS.iter().position(|name| *name == tag)) else { return };
    let influence = match world.party.companions[companion].influence {
        UNKNOWN => table.int(row, table.column("BaseInfluence")).unwrap_or(0),
        influence => influence,
    };
    world.party.companions[companion].influence = influence;

    let is_example = |id: &&ObjectId| of(world, **id).is_some_and(|creature| creature.membership.made_by_player);
    let example = world.party.members().iter().find(is_example).copied().unwrap_or(world.party.leader());
    let of_player = by_rules(world, content, example, |it| (it.modifier(ke_rules::Ability::Charisma), it.example()));
    let (charisma, strength) = of_player.unwrap_or_default();
    let player = Alignment::new(number(world, PLAYER));
    let drawn = own.beside(player, influence.saturating_add(3 * charisma), strength);
    change(world, id, |creature| creature.sheet.alignment = drawn);
    effect::settle(world, content, id);
}

/// The influence on a companion before anything has asked for it.
pub(super) const UNKNOWN: i32 = -1;

/// K2 0x00687230.
fn set_influence(ctx: &mut Ctx<'_>, number: i32, influence: i32) {
    let Some(companion) = known(ctx, number) else { return };
    let before = ctx.world.party.companions[usize::from(companion)].influence;
    let influence = influence.clamp(0, 100);
    bind(ctx, companion, before, influence, influence > before);
}

/// K2 0x00687230.
fn modify_influence(ctx: &mut Ctx<'_>, number: i32, change: i32) {
    let Some(companion) = known(ctx, number) else { return };
    let before = match ctx.world.party.companions[usize::from(companion)].influence {
        UNKNOWN => 50,
        influence => influence,
    };
    bind(ctx, companion, before, before.wrapping_add(change).clamp(0, 100), change > 0);
}

/// Changes the influence on a companion, who then moves with it if it is in the world.
fn bind(ctx: &mut Ctx<'_>, companion: u8, before: i32, influence: i32, grows: bool) {
    let entry = &mut ctx.world.party.companions[usize::from(companion)];
    entry.influence = influence;
    let object = entry.object;
    if before != influence {
        let news = if grows { News::InfluenceGained(companion) } else { News::InfluenceLost(companion) };
        summary::note(ctx.world, news);
        follow_player(ctx.world, ctx.content, object);
    }
}
