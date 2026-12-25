use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::FeatId;

use super::harm::{NEUTRAL, side};
use super::{Order, State, Targets, attack, blame, close_round, is_out, note_deed, state, state_mut, voice};
use crate::ai;
use crate::ambience;
use crate::animation;
use crate::faction::{self, ENEMY, reputation};
use crate::object::{Hook, Object, ObjectType};
use crate::script::Ctx;
use crate::task::{self, Task};
use crate::world::World;

/// How long a creature counts as fighting after the last sign of a fight, in milliseconds.
const CALM: i32 = 8000;

/// How far somebody of the party calls the others, in metres.
const PARTY_CALL: f32 = 30.0;

/// How far giving up is seen, in metres (K1 0x00518990).
const SURRENDER_REACH: f32 = 250.0;

/// Why a creature counts as fighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatAlert")]
pub struct Alert {
    /// Whether somebody means to attack it. The others only stand by because somebody near them fights.
    pub is_involved: bool,
    /// How much longer it counts, in milliseconds.
    pub(super) left: i32,
    /// K2: whether it only looks as if it fought, because a script says so. That lasts until the script ends it.
    pub is_fake: bool,
}

/// The creature counts as fighting from now on, or for longer (K1 0x004f2610).
pub(crate) fn alarm(ctx: &mut Ctx<'_>, id: ObjectId, is_involved: bool) {
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get(id).filter(|object| object.creature().is_some()) else { return };
    if side(world, object) == NEUTRAL {
        stand_down(ctx, id);
        return;
    }
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    let before = state.alert;
    let is_involved_now = is_involved || before.is_some_and(|alert| alert.is_involved);
    state.alert = Some(Alert { is_involved: is_involved_now, left: CALM, is_fake: false });
    let is_strange = !world.party.contains(id);
    animation::set_ready(world, ctx.content, id, true);
    if before.is_none() && is_involved && is_strange && world.random.combat.below(10) < 3 {
        voice::battle_cry(ctx, id);
    }
}

/// Lets a creature look as if it fought, or ends that (K2 0x00699e80, 0x0057a560). A real fight goes before.
pub(super) fn pretend(ctx: &mut Ctx<'_>, id: ObjectId, fights: bool) {
    let Some(object) = ctx.world.objects.get(id).filter(|object| object.creature().is_some()) else { return };
    let can = fights && side(ctx.world, object) != NEUTRAL;
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return };
    match state.alert {
        Some(alert) if !alert.is_fake => {}
        _ if can => {
            state.alert = Some(Alert { is_involved: false, left: CALM, is_fake: true });
            animation::set_ready(ctx.world, ctx.content, id, true);
        }
        Some(_) => stand_down(ctx, id),
        None => {}
    }
}

/// The creature is out of the fight and forgets whom it dealt with and what it was about to do.
pub fn stand_down(ctx: &mut Ctx<'_>, id: ObjectId) {
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get_mut(id) else { return };
    object.harm.hostile = ObjectId::INVALID;
    let Some(creature) = object.creature_mut() else { return };
    let is_in_round = creature.combat.round.is_running();
    if is_in_round {
        close_round(world, id);
        note_deed(world, id, None);
    }
    let Some(state) = state_mut(&mut world.objects, id) else { return };
    let before = std::mem::take(state);
    *state = State {
        round: before.round,
        // Who is about to attack, and whom the player has chosen next, is still known.
        targets: Targets { next: before.targets.next, attacker: before.targets.attacker, ..Targets::default() },
        weapon: before.weapon,
        faces: before.faces,
        variant: before.variant,
        excited: before.excited,
        seen: before.seen,
        ..State::default()
    };
    animation::set_ready(world, ctx.content, id, false);
}

/// Lets a creature and those of its faction near it know that it has to do with `other` (K1 0x004fbbe0).
///
/// Whom `other` takes for an enemy counts as fighting, and as involved when `other` means to attack just that one.
pub(crate) fn announce(ctx: &mut Ctx<'_>, id: ObjectId, other: ObjectId) {
    let aims = state(&ctx.world.objects, other).map(|state| [state.targets.chosen, state.targets.chosen_for_power]);
    let is_aim = |id: ObjectId| aims.is_some_and(|aims| aims.contains(&id));
    if id == other || hates(ctx.world, other, id) {
        alarm(ctx, id, is_aim(id));
    }
    let world = &*ctx.world;
    let Some(object) = world.objects.get(id).filter(|object| object.creature().is_some()) else { return };
    // Somebody whom the story protects doesn't drag others into a fight.
    if object.plot {
        return;
    }
    let (from, faction, in_party) = (object.position(), side(world, object), world.party.contains(id));
    let friends = world.objects.of_type(ObjectType::Creature).filter(|friend| side(world, friend) == faction);
    let near = friends.filter(|friend| {
        let reach = if in_party { PARTY_CALL } else { ai::reach(ctx.world, ctx.content, friend).0 };
        friend.position().distance_squared(from) <= reach * reach
    });
    let friends: Vec<ObjectId> = near.map(Object::id).filter(|friend| hates(world, other, *friend)).collect();
    for friend in friends {
        alarm(ctx, friend, is_aim(friend));
        excite(ctx, friend);
    }
}

/// Whether `id` takes `other` for an enemy.
pub fn hates(world: &World, id: ObjectId, other: ObjectId) -> bool {
    reputation(&world.objects, &world.party, &world.factions, other, id) <= ENEMY
}

/// The music of a fight plays as long as the member that the player controls is excited and sees an enemy near by (K1
/// 0x004f3580).
fn excite(ctx: &mut Ctx<'_>, id: ObjectId) {
    /// The row of `excitedduration.2da` for damage. The one for powers has the same time.
    const DAMAGE: usize = 1;
    const NEAR: f32 = 30.0;
    let table = ctx.content.table("excitedduration");
    let duration = table.and_then(|table| table.int(DAMAGE, table.column("DURATION"))).unwrap_or(0);
    let Some(state) = state_mut(&mut ctx.world.objects, id).filter(|state| state.excited < duration) else { return };
    state.excited = duration;
    if ctx.world.party.leader() == id && nearest_enemy(ctx, id, NEAR).is_some() {
        ambience::fight(ctx, true);
    }
}

/// Lets the excitement wear off (K1 0x004ed110).
pub(super) fn soothe(ctx: &mut Ctx<'_>, id: ObjectId, elapsed: i32) {
    let Some(state) = state_mut(&mut ctx.world.objects, id).filter(|state| state.excited > 0) else { return };
    state.excited = (state.excited - elapsed).max(0);
    if state.excited == 0 && ctx.world.party.leader() == id {
        ambience::fight(ctx, false);
    }
}

/// The nearest enemy that a creature sees and has a clear view of, less than `reach` metres from body to body (K1
/// 0x004f2de0).
pub(super) fn nearest_enemy(ctx: &Ctx<'_>, id: ObjectId, reach: f32) -> Option<ObjectId> {
    nearest(ctx, id, id, reach)
}

/// The enemy of `id` that is nearest to it among those that `observer` sees. Whoever has just fallen is a good observer: it
/// saw its friends.
pub(super) fn nearest(ctx: &Ctx<'_>, observer: ObjectId, id: ObjectId, reach: f32) -> Option<ObjectId> {
    let world = &*ctx.world;
    let me = world.objects.get(id)?;
    let senses = &world.objects.get(observer)?.creature()?.routine.senses;
    let space = |object: &Object| attack::body(ctx.content, object).space;
    let mut best: Option<(f32, ObjectId)> = None;
    for other in world.objects.placed().iter().copied().filter(|other| *other != id && *other != observer) {
        let Some(object) = world.objects.get(other).filter(|object| object.creature().is_some()) else { continue };
        let is_enemy = if observer == id { hates(world, id, other) } else { hates(world, other, id) };
        if !is_enemy || is_out(world, other) || !senses.of(other).is_some_and(|noticed| noticed.seen) {
            continue;
        }
        let distance = object.position().distance(me.position()) - space(me) - space(object);
        let is_nearer = distance < best.map_or(reach, |(nearest, _)| nearest);
        if is_nearer && attack::has_clear_view(ctx, me, object.position(), other) {
            best = Some((distance, other));
        }
    }
    best.map(|(_, other)| other)
}

/// An object is attacked: it remembers by whom, everybody near hears of it, and its script runs (K1 0x004fece0, and
/// 0x0058b850 and 0x00587ba0 for doors and placeables).
pub(super) fn be_attacked(ctx: &mut Ctx<'_>, attacker: ObjectId, id: ObjectId, feat: Option<FeatId>) {
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let is_creature = object.creature().is_some();
    (object.harm.attacker, object.harm.feat) = (attacker, feat);
    blame(ctx.world, id, attacker);
    announce(ctx, attacker, if is_creature { id } else { ObjectId::INVALID });
    if is_creature {
        announce(ctx, id, attacker);
        if is_out(ctx.world, id) {
            return;
        }
    }
    ctx.run_hook(id, Hook::Attacked);
}

/// A creature leaves its fight and drops everything it was about to do (K1 0x004fdaa0).
pub fn cancel(ctx: &mut Ctx<'_>, id: ObjectId) {
    task::clear(ctx.world, id);
    stand_down(ctx, id);
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.targets.opponent = ObjectId::INVALID;
    }
}

/// A creature gives up: it leaves its fight and goes over to a faction that never fights, and all within a wide circle who
/// take it for an enemy leave theirs (K1 0x00518990).
pub(super) fn surrender(ctx: &mut Ctx<'_>, id: ObjectId) {
    cancel(ctx, id);
    let world = &*ctx.world;
    let Some(from) = world.objects.get(id).map(Object::position) else { return };
    let near = world.objects.placed().iter().filter_map(|foe| world.objects.get(*foe)).filter(|foe| {
        let is_other = foe.creature().is_some() && foe.id() != id && !world.is_dead(foe.id());
        is_other && foe.position().distance_squared(from) <= SURRENDER_REACH * SURRENDER_REACH
    });
    let foes: Vec<ObjectId> = near.map(Object::id).filter(|foe| hates(world, *foe, id)).collect();
    for foe in foes {
        cancel(ctx, foe);
    }
    faction::join(ctx.world, id, NEUTRAL);
}

/// Nobody in the area fights this creature any longer (K1 0x004fd960).
pub(super) fn pacify(ctx: &mut Ctx<'_>, id: ObjectId) {
    let is_against = |other: &&Object| {
        let targets = other.creature().map(|creature| creature.combat.targets).unwrap_or_default();
        let aims = [targets.chosen, targets.attacked, targets.chosen_for_power, targets.powered, other.harm.hostile];
        aims.contains(&id)
    };
    let hostile: Vec<ObjectId> =
        ctx.world.objects.of_type(ObjectType::Creature).filter(is_against).map(Object::id).collect();
    for other in hostile {
        stand_down(ctx, other);
        if let Some(object) = ctx.world.objects.get_mut(other) {
            object.tasks.retain(|task| !matches!(task, Task::Combat(Order::Attack(assault)) if assault.target == id));
        }
    }
}
