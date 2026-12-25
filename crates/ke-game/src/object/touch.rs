//! What somebody does to a door or a box, and who hears of it.

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use super::{Hook, Object};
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
}

impl Touch {
    /// The object remembers who it was. Gives back the script to run (K1 0x00587ba0, 0x0058b850).
    pub(crate) fn hear(self, object: &mut Object, by: ObjectId) -> Option<Hook> {
        let is_usable = object.placeable().is_some_and(|placeable| placeable.usable);
        let last = &mut object.last;
        let (who, hook) = match self {
            Self::Opened => (&mut last.opened_by, Hook::Open),
            Self::Closed => (&mut last.closed_by, Hook::Close),
            Self::Used if is_usable => (&mut last.used_by, Hook::Used),
            Self::Used => return None,
            Self::Locked => (&mut last.locked_by, Hook::Lock),
            Self::Unlocked => (&mut last.unlocked_by, Hook::Unlock),
            Self::FailedToOpen => (&mut last.entering, Hook::FailToOpen),
        };
        *who = by;
        Some(hook)
    }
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
