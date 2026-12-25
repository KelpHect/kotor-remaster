//! What somebody does to a door or a box, and who hears of it.

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use super::{Hook, Noise, Object};
use crate::door;
use crate::messages;
use crate::script::{Ctx, Table};

/// Something that somebody did to a door or placeable. Its script for that runs once the others that wait have run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Touch {
    /// Looked into it.
    Opened,
    /// Stopped looking into it.
    Closed,
    /// Used it.
    Used,
    /// Locked it.
    Locked,
    /// Unlocked it.
    Unlocked,
    /// Tried to open it in vain.
    FailedToOpen,
    /// K2: worked on its lock in vain. It is the same to the script, but the player already knows that it is locked.
    FailedToUnlock,
}

/// A door or placeable hears what somebody did to it: it remembers who it was, and its script runs (K1 0x00587ba0,
/// 0x0058b850).
pub(crate) fn hear(ctx: &mut Ctx<'_>, by: ObjectId, thing: ObjectId, touch: Touch) {
    let Some(object) = ctx.world.objects.get_mut(thing) else { return };
    let (is_door, is_usable) = (object.door().is_some(), object.placeable().is_some_and(|placeable| placeable.usable));
    let last = &mut object.last;
    let (who, hook) = match touch {
        Touch::Opened => (&mut last.opened_by, Hook::Open),
        Touch::Closed => (&mut last.closed_by, Hook::Close),
        Touch::Used if is_usable => (&mut last.used_by, Hook::Used),
        Touch::Used => return,
        Touch::Locked => (&mut last.locked_by, Hook::Lock),
        Touch::Unlocked => (&mut last.unlocked_by, Hook::Unlock),
        Touch::FailedToOpen | Touch::FailedToUnlock => (&mut last.entering, Hook::FailToOpen),
    };
    *who = by;
    ctx.run_hook(thing, hook);
    if is_door && touch == Touch::FailedToOpen {
        // The script may have opened it.
        let is_locked = ctx.world.objects.get(thing).and_then(Object::lock).is_some_and(|lock| lock.locked);
        if is_locked {
            say_locked(ctx, by, thing);
        }
    }
}

/// The player tries something that is locked: it rattles, and says so in the place of its name (K1 0x005fcd10,
/// K2 0x0078f160).
pub(crate) fn say_locked(ctx: &mut Ctx<'_>, who: ObjectId, thing: ObjectId) {
    const LOCKED: u32 = 1437;
    const REMARK: u32 = 1439;
    if ctx.world.party.leader() != who {
        return;
    }
    let Some(object) = ctx.world.objects.get(thing) else { return };
    if let Some(door) = object.door() {
        Noise::Locked.play(ctx.content, "genericdoors", door.appearance, object.position() + door::EAR, ctx.output);
    } else if let Some(placeable) = object.placeable() {
        Noise::Locked.play(ctx.content, "placeables", placeable.appearance, object.position(), ctx.output);
    }
    let remark = messages::words(ctx.world, ctx.content, REMARK);
    messages::remark(ctx.world, thing, remark);
    messages::tell(ctx.world, ctx.content, who, LOCKED, &[]);
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetLastOpenedBy, |ctx: &mut Ctx<'_>| of_thing(ctx, |object| object.last.opened_by));
    table.add(Action::GetLastClosedBy, |ctx: &mut Ctx<'_>| of_thing(ctx, |object| object.last.closed_by));
    table.add(Action::GetLastLocked, |ctx: &mut Ctx<'_>| of_thing(ctx, |object| object.last.locked_by));
    table.add(Action::GetLastUnlocked, |ctx: &mut Ctx<'_>| of_thing(ctx, |object| object.last.unlocked_by));
    // A door gives who opened it (K1 0x0053b570).
    table.add(Action::GetLastUsedBy, |ctx: &mut Ctx<'_>| {
        of_thing(ctx, |object| if object.door().is_some() { object.last.opened_by } else { object.last.used_by })
    });
}

/// What the door or placeable remembers that runs the script. Nothing else remembers any of this.
fn of_thing(ctx: &Ctx<'_>, who: impl FnOnce(&Object) -> ObjectId) -> ObjectId {
    let object = ctx.world.objects.get(ctx.caller());
    object.filter(|object| object.door().is_some() || object.placeable().is_some()).map_or(ObjectId::INVALID, who)
}
