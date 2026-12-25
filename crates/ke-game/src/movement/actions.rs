//! The script actions about movement.

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_script::{Action, Location};

use super::{Gait, State, Walk};
use crate::object::Object;
use crate::script::{Ctx, Table};
use crate::task::Task;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ActionMoveToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>, run: bool| {
        push(ctx, Walk::to(to.position).at(gait(run)));
    });
    table.add(Action::ActionForceMoveToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>, run: bool, seconds: f32| {
        push(ctx, Walk::to(to.position).at(gait(run)).for_at_most(millis(seconds)));
    });
    table.add(Action::GetAttemptedMovementTarget, |ctx: &mut Ctx<'_>| {
        of(ctx, ctx.caller()).map_or(ObjectId::INVALID, |movement| movement.target)
    });
    table.add(Action::GetBlockingDoor, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map_or(ObjectId::INVALID, |object| object.last.blocked_by)
    });
    table.add(Action::GetBlockingCreature, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(ObjectId::INVALID, State::bumped_into)
    });
    // Both give the row of its speeds. They differ for objects that aren't creatures (K1 0x0053cc70, 0x0053bd90).
    table.add(Action::GetMovementRate, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(0, |movement| movement.speed)
    });
    table.add(Action::GetCreatureMovmentType, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(1, |movement| movement.speed)
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, creature: ObjectId) -> Option<&'a State> {
    ctx.world.objects.get(creature).and_then(Object::creature).map(|creature| &creature.movement)
}

fn gait(run: bool) -> Gait {
    if run { Gait::Run } else { Gait::Walk }
}

/// The original cuts the time to whole milliseconds.
fn millis(seconds: f32) -> u64 {
    (seconds * 1000.0) as u64
}

/// Adds a walk to the tasks of the object that runs the script. It needn't take orders (K1 0x0053fe00).
fn push(ctx: &mut Ctx<'_>, walk: Walk) {
    let caller = ctx.caller();
    if let Some(object) = ctx.world.objects.get_mut(caller).filter(|object| object.creature().is_some()) {
        object.tasks.push(Task::Walk(walk));
    }
}
