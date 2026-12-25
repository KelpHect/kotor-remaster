//! Effects that make something else of an object: its looks, its faction, and the fury of K2.

use ke_frame::ObjectId;
use ke_script::Effect;

use super::{Arrival, Fate, Kind, int, remove, set_ints};
use crate::ai;
use crate::combat;
use crate::faction;
use crate::globals::Global;
use crate::object::{Object, ObjectType, look};
use crate::script::Ctx;
use crate::task;
use crate::world::World;

/// A disguise takes the place of the one before. The dead don't put one on (K1 0x004e31d0).
pub(super) fn disguise(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    let is_new = arrival == Arrival::New;
    let object = ctx.world.objects.get(target).filter(|object| object.creature().is_some());
    let Some(object) = object.filter(|_| !is_new || !ctx.world.is_dead(target)) else { return Fate::Gone };
    let other = object.effects.of(Kind::Disguise).map(|other| other.id).find(|other| *other != effect.id);
    if let Some(other) = other {
        remove(ctx, target, other);
    }
    look::disguise(ctx.world, ctx.content, target, int(effect, 0), is_new);
    Fate::Stays
}

/// A body that will vanish keeps its disguise until then (K1 0x004dcac0).
pub(super) fn undisguise(ctx: &mut Ctx<'_>, target: ObjectId) {
    let vanishes = ctx.world.objects.get(target).is_some_and(|object| object.remains.destroyable);
    if !(vanishes && ctx.world.is_dead(target)) {
        look::undisguise(ctx.world, ctx.content, target);
    }
}

/// Lets somebody belong to another faction for a time. The player's character never does (K2 0x005951a0).
pub(super) fn convert(ctx: &mut Ctx<'_>, target: ObjectId, effect: &mut Effect, arrival: Arrival) -> Fate {
    if arrival == Arrival::Restored {
        return Fate::Stays;
    }
    let new = int(effect, 0);
    let exists = usize::try_from(new).is_ok_and(|new| ctx.content.table("repute").is_some_and(|it| new < it.rows()));
    let Some(object) = ctx.world.objects.get(target) else { return Fate::Gone };
    if !exists || object.creature().is_some_and(|creature| creature.sheet.is_player()) {
        return Fate::Gone;
    }
    set_ints(effect, &[new, object.faction]);
    change_sides(ctx, target, new);
    Fate::Stays
}

/// Lets somebody go back to its own faction. Scripts keep a number of the campaign for each of the powers that confuse, and
/// that says now that nobody is confused by it (K2 0x005953e0).
pub(super) fn revert(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect) {
    let number = match effect.spell {
        184 => Some("000_Beast_Conf_Active"),
        200 => Some("000_Human_Conf_Active"),
        269 => Some("000_Droid_Conf_Active"),
        _ => None,
    };
    if let Some(number) = number {
        ctx.world.globals.set(number, Global::Number(0));
    }
    change_sides(ctx, target, int(effect, 1));
}

/// Somebody forgets what it was about to do and whom it has noticed, and looks at everybody anew.
fn change_sides(ctx: &mut Ctx<'_>, id: ObjectId, faction: i32) {
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    if matches!(object.object_type(), ObjectType::Door | ObjectType::Placeable) {
        object.faction = faction;
        return;
    }
    faction::join(ctx.world, id, faction);
    task::clear(ctx.world, id);
    if !combat::is_out(ctx.world, id) {
        ai::look_anew(ctx.world, ctx.content, id);
    }
}

/// A fury begins without a kill, also when there was one already (K2 0x00594f50).
pub(super) fn enrage(world: &mut World, id: ObjectId) -> Fate {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.condition.fury = Some(0);
    }
    Fate::Stays
}

/// It is over with the last of its effects (K2 0x005950b0).
pub(super) fn soothe(world: &mut World, id: ObjectId, effect: &Effect) {
    let Some(object) = world.objects.get_mut(id) else { return };
    if object.effects.of(Kind::Fury).all(|other| other == effect)
        && let Some(creature) = object.creature_mut()
    {
        creature.condition.fury = None;
    }
}

/// Counts a kill, which makes a fury worse, six times at most. K2 counts it when the blows are rolled that will kill (K2
/// 0x006dea90).
pub(crate) fn count_kill(world: &mut World, id: ObjectId) {
    let creature = world.objects.get_mut(id).and_then(Object::creature_mut);
    if let Some(kills) = creature.and_then(|creature| creature.condition.fury.as_mut()) {
        *kills = (*kills + 1).min(6);
    }
}
