//! What the player tells the leader to do with the things around it.

use ke_frame::{ObjectId, PlayerAction};

use crate::combat;
use crate::door::Leaf;
use crate::object::handling::{self, Deed};
use crate::script::Ctx;
use crate::task::Task;

/// The leader does something with a door or a placeable (K1 0x005254c0).
pub(crate) fn act(ctx: &mut Ctx<'_>, action: PlayerAction, thing: ObjectId) {
    let id = ctx.world.party.leader();
    let Some(object) = ctx.world.objects.get(thing) else { return };
    let is_locked = object.lock().is_some_and(|lock| lock.locked);
    let deed = match action {
        PlayerAction::Open => object.door().map(|door| match door.goal() {
            Leaf::Closed => Deed::Open,
            _ => Deed::Close,
        }),
        PlayerAction::Use => object.placeable().map(|_| Deed::Use),
        PlayerAction::Unlock => is_locked.then_some(Deed::Unlock { tool: None }),
        _ => None,
    };
    let is_door = object.door().is_some();
    let Some(deed) = deed else { return };
    let Some(leader) = ctx.world.objects.get_mut(id).filter(|leader| leader.commandable) else { return };
    // For a door it drops everything else. Before it goes to a box it finishes what it does with another thing, but no
    // fight and no walk.
    if is_door || !leader.tasks.waiting().any(is_finished_first) {
        leader.tasks.clear();
        combat::forget_attacks(ctx.world, id);
    }
    handling::order(ctx, id, deed, thing);
}

/// K1 0x004ebb70.
fn is_finished_first(task: &Task) -> bool {
    matches!(task, Task::Handle(_) | Task::Item(_))
}
