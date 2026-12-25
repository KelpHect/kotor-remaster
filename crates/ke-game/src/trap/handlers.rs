use std::sync::Arc;

use ke_frame::ObjectId;
use ke_script::{Action, Location, Text};

use super::work::{New, put};
use super::{Farewell, Trap, of, trap_mut};
use crate::area;
use crate::event::{Event, Signal, What};
use crate::object::Object;
use crate::script::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    // Nothing else than a mine says anything here, but the original would tell what the template of a trigger says
    // (K1 0x0053a000, 0x0054c0e0).
    table.add(Action::GetIsTrapped, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx.world, id).is_some());
    table.add(Action::GetTrapDisarmable, |ctx: &mut Ctx<'_>, id: ObjectId| says(ctx, id, |trap| trap.is_disarmable));
    table.add(Action::GetTrapDetectable, |ctx: &mut Ctx<'_>, id: ObjectId| says(ctx, id, |trap| trap.is_detectable));
    table.add(Action::GetTrapFlagged, |ctx: &mut Ctx<'_>, id: ObjectId| says(ctx, id, |trap| trap.is_flagged));
    table.add(Action::GetTrapOneShot, |ctx: &mut Ctx<'_>, id: ObjectId| says(ctx, id, |trap| trap.is_one_shot));
    table.add(Action::GetTrapBaseType, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx.world, id).and_then(|trap| trap.kind).map_or(-1, i32::from)
    });
    table.add(Action::GetTrapCreator, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx.world, id).map_or(ObjectId::INVALID, |trap| trap.creator)
    });
    table.add(Action::GetTrapKeyTag, |ctx: &mut Ctx<'_>, id: ObjectId| -> Text {
        of(ctx.world, id).map(|trap| trap.key.clone()).unwrap_or_default()
    });
    table.add(Action::GetTrapDisarmDC, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx.world, id).map_or(0, |trap| trap.disarm_dc(ctx.world, ctx.content))
    });
    table.add(Action::GetTrapDetectDC, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx.world, id).map_or(0, |trap| trap.detect_dc(ctx.world, ctx.content))
    });
    table.add(Action::GetTrapDetectedBy, |ctx: &mut Ctx<'_>, id: ObjectId, creature: ObjectId| {
        says(ctx, id, |trap| trap.is_noticed_by(creature))
    });
    table.add(Action::SetTrapDetectedBy, |ctx: &mut Ctx<'_>, id: ObjectId, creature: ObjectId| {
        let is_creature = ctx.world.objects.get(creature).is_some_and(|object| object.creature().is_some());
        let trap = trap_mut(ctx.world, id).filter(|_| is_creature);
        let is_done = trap.is_some();
        if let Some(trap) = trap {
            trap.notice(creature);
        }
        is_done
    });
    table.add(Action::SetTrapDisabled, set_trap_disabled);
    table.add(Action::GetNearestTrapToObject, nearest_trap);
    table.add(Action::GetLastDisarmed, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map_or(ObjectId::INVALID, |object| object.last.disarmer)
    });
    // The original never notes who that was (K1 0x0053b480).
    table.add(Action::GetLastTrapDetected, |_: &mut Ctx<'_>, _: ObjectId| ObjectId::INVALID);
    table.k2(Action::GetOwnerDemolitionsSkill, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx.world, id).map_or(0, |trap| trap.creator_skill)
    });
    table.k2(Action::SpawnMine, spawn_mine);
    // It hurts nobody: the script does that itself (K2 0x0069bb60).
    table.k2(Action::DetonateMine, |ctx: &mut Ctx<'_>, id: ObjectId| {
        if let Some(trap) = trap_mut(ctx.world, id) {
            trap.farewell = Farewell::Burst;
            area::destroy_later(ctx.world, id, 0);
        }
    });
}

fn says(ctx: &Ctx<'_>, id: ObjectId, what: impl FnOnce(&Trap) -> bool) -> bool {
    of(ctx.world, id).is_some_and(what)
}

/// Makes a mine harmless without any roll. It hears of it, and is gone a moment later (K1 0x0054c0e0).
fn set_trap_disabled(ctx: &mut Ctx<'_>, id: ObjectId) {
    if of(ctx.world, id).is_none() {
        return;
    }
    let (caller, now) = (ctx.caller(), ctx.world.clock.now());
    ctx.world.events.signal(now, caller, id, Signal::Disarmed);
    ctx.world.events.post(Event { due: now + 1, caller, target: id, what: What::Destroy });
}

/// The mine that is nearest to an object, of all or only of those that it has noticed (K1 0x0054a090).
fn nearest_trap(ctx: &mut Ctx<'_>, target: ObjectId, only_noticed: bool) -> ObjectId {
    let world = &*ctx.world;
    let Some(place) = world.objects.get(target).map(Object::position) else { return ObjectId::INVALID };
    let mines = world.area.regions.iter().filter_map(|region| {
        let mine = world.objects.get(region.object)?;
        let trap = mine.trap().filter(|trap| !only_noticed || trap.is_noticed_by(target));
        trap.map(|_| (mine.position().distance_squared(place), mine.id()))
    });
    // Of two that are as near the first one counts.
    mines.min_by(|(first, _), (second, _)| first.total_cmp(second)).map_or(ObjectId::INVALID, |(_, mine)| mine)
}

/// K2: a script lays a mine. Without a creature or a placeable that has done it, it is an enemy of the player
/// (K2 0x00694470).
fn spawn_mine(ctx: &mut Ctx<'_>, kind: i32, place: Arc<Location>, detect: i32, disarm: i32, creator: ObjectId) {
    const HOSTILE: i32 = 1;
    let owner =
        ctx.world.objects.get(creator).filter(|owner| owner.creature().is_some() || owner.placeable().is_some());
    let faction = owner.map_or(HOSTILE, |owner| owner.faction);
    let new = New { kind: kind as u8, creator, place: place.position, difficulties: [detect, disarm], faction };
    put(ctx.world, ctx.content, new);
}
