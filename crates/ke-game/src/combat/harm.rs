use ke_frame::{Alert, Notice, ObjectId, RisingText};
use ke_reflect::Reflect;
use ke_rules::{Damage, DamageTypes, FeatId, take_damage};

use super::voice::{self, Call};
use super::{News, close_round, is_helpless, log, note_deed, state_mut};
use crate::animation::{self, Ambient, Animation};
use crate::area;
use crate::clock::Time;
use crate::content::Content;
use crate::effect::{self, Faculties};
use crate::encounter;
use crate::event::{Event, Signal, What};
use crate::faction::{ENEMY, PLAYER, reputation};
use crate::growth::reward_kill;
use crate::movement;
use crate::object::{Hook, Object, ObjectType, broke, by_rules};
use crate::party;
use crate::script::Ctx;
use crate::task;
use crate::world::World;

/// The hit points of the dead (K1 0x004e0ac0).
const DEAD: i32 = -11;

/// The faction that never fights. The dead belong to it, and those who gave up.
pub(super) const NEUTRAL: i32 = 5;

/// What an object remembers of those who did something to it. Scripts ask for it, also much later.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Harm {
    /// Who attacked it last, whether that hurt or not.
    pub attacker: ObjectId,
    /// Who last did something hostile and can still be held to account for it.
    pub hostile: ObjectId,
    /// Who last took hit points from it.
    pub damager: ObjectId,
    /// Who killed it.
    pub killer: ObjectId,
    /// The way in which it was attacked last, if that was a special one.
    pub feat: Option<FeatId>,
    /// What it was hurt with last.
    pub damage: Damage,
}

/// Damage on its way to an object.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Hurt {
    /// How much.
    pub damage: Damage,
    /// Where it comes from.
    pub cause: Cause,
}

/// Where damage comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "DamageCause")]
pub enum Cause {
    /// An attack. What protects the target has already taken its part, when the attack was rolled.
    Blow,
    /// Anything else, such as a power, a mine or a script. The protection against these kinds takes its part now.
    Other(DamageTypes),
}

/// Takes hit points from an object (K1 0x004dfa40). Everybody who can cause damage goes through here.
pub fn damage(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, hurt: &Hurt) {
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get(id) else { return };
    if world.is_dead(id) || is_down(world, id) {
        return;
    }
    let is_plot = object.plot;
    let mut damage = if is_plot { Damage::default() } else { hurt.damage };
    if damage.total <= 0 && !is_plot {
        return;
    }
    let kind = object.object_type();
    if let Cause::Other(types) = hurt.cause {
        let total = protected(ctx, id, damage.total, types);
        damage = damage.cut_to(total);
    }
    match kind {
        ObjectType::Creature => {
            wound(ctx, id, by, damage);
            if hurt.cause != Cause::Blow {
                flinch(ctx, id, by, &damage);
                log::tell_damage(ctx, id, by, &damage);
            }
        }
        ObjectType::Door | ObjectType::Placeable => {
            batter(ctx, id, by, damage);
            log::tell_damage(ctx, id, by, &damage);
        }
        _ => {}
    }
}

/// What is left of damage that isn't from an attack: first immunity, then resistance, and of physical damage what a
/// reduction leaves. Protection wears out thereby.
fn protected(ctx: &mut Ctx<'_>, id: ObjectId, amount: i32, types: DamageTypes) -> i32 {
    let protection = by_rules(ctx.world, ctx.content, id, |it| it.protection());
    let mut protection = protection.unwrap_or_default();
    let amount = protection.immune(amount, types);
    let amount = protection.resist(amount, types);
    let left = if types.intersects(DamageTypes::PHYSICAL) { protection.reduce(amount, 0) } else { amount };
    effect::wear(ctx, id, protection.wear());
    left
}

fn wound(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, damage: Damage) {
    blame(ctx.world, id, by);
    let factor = ctx.world.party.contains(id).then(|| damage_factor(ctx.world, ctx.content));
    let is_leader = ctx.world.party.leader() == id;
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    (object.harm.damager, object.harm.damage) = (by, damage);
    if damage.total > 0 {
        let lost = take_damage(damage.total, factor, &mut []);
        let lost = effect::absorb(ctx, id, lost);
        if let Some(object) = ctx.world.objects.get_mut(id) {
            set_hit_points(object, object.hit_points - lost);
        }
        // The player reads what his character does to others and what it loses itself (K1 0x004dfa40, 0x004f3830).
        if ctx.world.party.leader() == by {
            rise(ctx, id, RisingText::Harm(damage.total));
        } else if is_leader {
            rise(ctx, id, RisingText::Harm(lost));
        }
    }
    if !is_leader && !ctx.world.is_dead(id) && !is_down(ctx.world, id) {
        ctx.run_hook(id, Hook::Damaged);
    }
    if ctx.world.is_dead(id) || is_down(ctx.world, id) {
        kill(ctx, id, by);
    }
}

/// A body twitches from what isn't a blow. Lightning and the dark side shake whoever stands about for a second, which also
/// comes off his round (K1 0x004dfa40).
fn flinch(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, damage: &Damage) {
    const SHAKEN: i32 = 1000;
    let Some(object) = ctx.world.objects.get(id) else { return };
    if damage.total <= 0 || is_out(ctx.world, id) || is_helpless(ctx.world, id) {
        return;
    }
    let shakes =
        DamageTypes::ELECTRICAL.iter().chain(DamageTypes::DARK_SIDE.iter()).any(|kind| damage.of_kind(kind) > 0);
    if !shakes {
        return animation::set(ctx.world, ctx.content, id, Animation::FLINCH, 1.0);
    }
    if !matches!(object.animation.wanted(), Animation::PAUSE | Animation::READY) {
        return;
    }
    if let Some(state) = state_mut(&mut ctx.world.objects, id).filter(|state| !state.round.is_held()) {
        state.round.hold(by, SHAKEN);
        state.round.shorten(SHAKEN);
    }
    animation::set(ctx.world, ctx.content, id, Animation::SPASM, 1.0);
}

/// Damages a door or a placeable. Its script hears of it as an event.
fn batter(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, damage: Damage) {
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get_mut(id) else { return };
    (object.harm.damager, object.harm.damage) = (by, damage);
    set_hit_points(object, object.hit_points - damage.total.max(0));
    world.events.signal(world.clock.now(), by, id, Signal::Combat(News::Damaged));
    if world.party.leader() == by && damage.total > 0 {
        rise(ctx, id, RisingText::Harm(damage.total));
    }
    if ctx.world.is_dead(id) {
        kill(ctx, id, by);
    }
}

/// How much of the damage members of the party take, by the difficulty (K1 0x004f3830).
pub(super) fn damage_factor(world: &World, content: &Content) -> f32 {
    let table = content.table("difficultyopt");
    let factor = table.and_then(|table| table.float(world.combat.difficulty.into(), table.column("MULTIPLIER")));
    factor.unwrap_or(1.0)
}

/// Sets the hit points now. An object that always keeps one keeps it (K1 0x004cc280).
pub(super) fn set_hit_points(object: &mut Object, points: i32) {
    object.hit_points = if object.immortal { points.max(1) } else { points };
}

/// Gives hit points back, up to those of somebody healthy (K1 0x004e0750). The dead and those who lie on the ground get
/// none. Gives back how many it was.
pub fn heal(ctx: &mut Ctx<'_>, id: ObjectId, amount: i32) -> i32 {
    if ctx.world.is_dead(id) || is_down(ctx.world, id) {
        return 0;
    }
    let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.creature().is_some()) else { return 0 };
    let amount = amount.min(object.max_hit_points - object.hit_points);
    set_hit_points(object, object.hit_points + amount);
    if ctx.world.party.contains(id) {
        rise(ctx, id, RisingText::Healing(amount));
    }
    amount
}

/// Lets a text rise from an object.
pub(super) fn rise(ctx: &mut Ctx<'_>, object: ObjectId, text: RisingText) {
    ctx.output.notices.push(Notice::Rising { object, text });
}

/// Whether a member of the party lies on the ground. It gets up again when the fight is over (K1 0x004ef890).
pub fn is_down(world: &World, id: ObjectId) -> bool {
    world.party.contains(id) && world.objects.get(id).is_some_and(|object| object.all_hit_points() < 1)
}

/// An object dies, whatever hit points it has left (K1 0x004e0ac0).
pub fn kill(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId) {
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get_mut(id).filter(|object| !object.plot && !object.remains.is_lying) else {
        return;
    };
    if object.immortal {
        object.hit_points = 1;
        return;
    }
    let is_creature = object.object_type() == ObjectType::Creature;
    task::clear(world, id);
    let Some(object) = world.objects.get_mut(id) else { return };
    if !is_creature {
        // Doors and placeables. Their script hears of it, and two seconds later they are gone.
        object.remains.is_lying = true;
        object.hit_points = object.hit_points.min(0);
        if let Some(behind) = broke(ctx, id) {
            kill(ctx, behind, by);
        }
        let world = &mut *ctx.world;
        world.events.signal(world.clock.now(), by, id, Signal::Combat(News::Broken));
        area::destroy_later(world, id, 2000);
        return;
    }
    object.harm.killer = by;
    object.remains.is_lying = true;
    object.hit_points = object.hit_points.min(0);
    if let Some(experience) = reward_kill(world, ctx.content, id) {
        log::tell_kill(ctx, id, by, experience);
        rise(ctx, id, RisingText::Experience(experience));
    }
    let world = &mut *ctx.world;
    if !world.party.contains(id)
        && let Some(object) = world.objects.get_mut(id)
    {
        object.faction = NEUTRAL;
    }
    close_round(world, id);
    note_deed(world, id, None);
    if let Some(state) = state_mut(&mut world.objects, id) {
        state.targets.opponent = ObjectId::INVALID;
        state.faces = ObjectId::INVALID;
    }
    ctx.run_hook(id, Hook::Death);
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    if let Some(creature) = object.creature_mut() {
        creature.condition.faculties = Faculties::NONE;
    }
    effect::end_at_death(ctx, id);
    lie_down(ctx, id);
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get_mut(id) else { return };
    object.hit_points = object.hit_points.min(DEAD);
    if world.party.contains(id) {
        let (now, module) = (world.clock.now(), world.module.object);
        world.events.signal(now, id, module, Signal::Combat(News::MemberFell(id)));
        if world.party.members().iter().any(|member| !is_down(world, *member)) {
            ctx.output.notices.push(Notice::Alert(Alert::MemberFallen));
        }
    } else {
        let delay = destroy_delay(ctx.content, object);
        encounter::lose(world, id);
        world.events.post(Event { due: world.clock.now() + delay, caller: by, target: id, what: What::Destroy });
    }
    voice::call(ctx, id, Call::Death);
    if ctx.world.party.leader() == id {
        party::lead_next_living(ctx);
    }
}

/// The body lies there from now on: on its back or on its face, as chance has it (K1 0x004e0ac0).
fn lie_down(ctx: &mut Ctx<'_>, id: ObjectId) {
    let world = &mut *ctx.world;
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return };
    let ambient = match creature.manner.ambient {
        same @ (Ambient::Dead | Ambient::DeadOnFace | Ambient::DeadProne) => same,
        _ if world.random.combat.draw() % 2 == 0 => Ambient::Dead,
        _ => Ambient::DeadOnFace,
    };
    animation::set_ambient(world, ctx.content, id, ambient);
}

/// How long a body lies there, in milliseconds.
fn destroy_delay(content: &Content, object: &Object) -> u64 {
    const USUAL: f32 = 3.0;
    let row = object.creature().and_then(|creature| usize::try_from(creature.appearance).ok());
    let seconds = content.table("appearance").and_then(|table| table.float(row?, table.column("DestroyObjectDelay")));
    (seconds.unwrap_or(USUAL) * 1000.0) as u64
}

/// Brings somebody back to life with one hit point, or with `percent` of all in K2 (K1 0x004e13c0, K2 0x00599050). Not
/// everybody can be.
pub fn resurrect(world: &mut World, id: ObjectId, percent: i32) {
    let Some(object) = world.objects.get_mut(id).filter(|object| object.creature().is_some()) else { return };
    if !object.remains.raiseable {
        return;
    }
    if object.hit_points < 1 {
        object.hit_points = (object.max_hit_points * percent / 100).max(1);
    }
    task::clear(world, id);
    let Some(object) = world.objects.get_mut(id) else { return };
    object.commandable = true;
    object.remains.is_lying = false;
    if let Some(creature) = object.creature_mut() {
        creature.condition.faculties = Faculties::ALL;
        creature.combat.rises = true;
    }
}

/// Notes who has last done something hostile to an object (K1 0x004cc0c0).
///
/// It isn't held against somebody who is dead or on the same side, and an object that the story protects holds nothing
/// against anybody.
pub fn blame(world: &mut World, id: ObjectId, actor: ObjectId) {
    let Some(object) = world.objects.get(id) else { return };
    let hostile = match world.objects.get(actor) {
        _ if object.plot => ObjectId::INVALID,
        // Somebody who no longer exists changes nothing.
        None => return,
        Some(culprit) => {
            let is_able = culprit.creature().is_some() && actor != id && !is_out(world, actor);
            if is_able && object.creature().is_some() && side(world, object) == side(world, culprit) {
                return;
            }
            if is_able { actor } else { ObjectId::INVALID }
        }
    };
    if let Some(object) = world.objects.get_mut(id) {
        object.harm.hostile = hostile;
    }
}

/// The faction that a creature fights for. The party has the player's.
pub(super) fn side(world: &World, object: &Object) -> i32 {
    if world.party.contains(object.id()) { PLAYER } else { object.faction }
}

/// Whether nothing can be done with somebody any more: it is gone, dead or lies on the ground.
pub fn is_out(world: &World, id: ObjectId) -> bool {
    !world.objects.contains(id) || world.is_dead(id) || is_down(world, id)
}

/// When members of the party get up who lie on the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Recovery {
    /// When somebody lay there last, in the step before.
    seen: Option<Time>,
    /// How long ago the last look for enemies was, in milliseconds.
    since_look: u64,
    /// How long there has been no enemy who sees the party.
    quiet: u64,
}

/// Lets those who lie on the ground get up when no enemy has seen the party for five seconds (K1 0x004b6da0, K2
/// 0x0053a0c0). When all of them lie there, the game is lost.
pub(crate) fn recover(ctx: &mut Ctx<'_>) {
    /// How often it looks for enemies, in milliseconds.
    const LOOK: u64 = 1000;
    /// How long it has to be quiet.
    const QUIET: u64 = 5000;
    let now = ctx.world.clock.now();
    let world = &mut *ctx.world;
    let members = world.party.members().to_vec();
    let fallen: Vec<ObjectId> = members.iter().copied().filter(|member| is_down(world, *member)).collect();
    if fallen.is_empty() {
        world.combat.recovery = Recovery::default();
        return;
    }
    if fallen.len() == members.len() {
        world.combat.is_lost = true;
        return;
    }
    let recovery = &mut world.combat.recovery;
    let elapsed = recovery.seen.replace(now).map_or(0, |seen| now.since(seen));
    recovery.since_look += elapsed;
    recovery.quiet += elapsed;
    if recovery.since_look > LOOK {
        recovery.since_look = 0;
        if is_watched(world, &members) {
            world.combat.recovery.quiet = 0;
        }
    }
    if world.combat.recovery.quiet > QUIET {
        for member in fallen {
            if let Some(place) = world.objects.get(member).map(Object::position) {
                movement::put(world, ctx.content, member, place, 5.0);
            }
            resurrect(world, member, 0);
        }
        movement::fetch_stragglers(world, ctx.content);
    }
}

/// Whether an enemy in the area sees somebody of the party.
pub(crate) fn is_watched(world: &World, members: &[ObjectId]) -> bool {
    let leader = world.party.leader();
    let is_enemy = |id: ObjectId| reputation(&world.objects, &world.party, &world.factions, id, leader) <= ENEMY;
    world.objects.placed().iter().filter(|id| !members.contains(id)).any(|id| {
        let Some(creature) = world.objects.get(*id).and_then(Object::creature) else { return false };
        let sees = |member: &ObjectId| creature.routine.senses.of(*member).is_some_and(|noticed| noticed.seen);
        is_enemy(*id) && members.iter().any(sees)
    })
}
