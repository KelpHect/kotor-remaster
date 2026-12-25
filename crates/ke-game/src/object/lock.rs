use ke_formats::objects::Lock as Written;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use super::Object;
use crate::content::Content;
use crate::script::{Ctx, Table};

/// The lock of a door or placeable.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Lock {
    /// Whether it is locked now.
    pub locked: bool,
    /// Whether it can be locked. Only scripts ask for it.
    pub lockable: bool,
    /// Whether nothing but the key opens it.
    pub key_required: bool,
    /// The tag of the key.
    pub key: Text,
    /// Whether the key is gone once it was used.
    pub uses_up_key: bool,
    /// How hard it is to open without the key.
    pub open_dc: u8,
    /// How hard it is to lock.
    pub close_dc: u8,
    /// K2: how hard it is, in steps.
    pub step: u8,
    /// K2: what comes to the step.
    pub step_modifier: i8,
}

impl Lock {
    pub(crate) fn new(from: &Written, content: &Content) -> Self {
        Self {
            locked: from.is_locked,
            lockable: from.is_lockable,
            key_required: from.key_required,
            key: content.encode(&from.key),
            uses_up_key: from.auto_remove_key,
            open_dc: from.open_dc,
            close_dc: from.close_dc,
            step: from.difficulty,
            step_modifier: from.difficulty_modifier,
        }
    }
}

impl Object {
    /// Its lock. Only doors and placeables have one.
    pub fn lock(&self) -> Option<&Lock> {
        self.door().map(|door| &door.lock).or_else(|| self.placeable().map(|placeable| &placeable.lock))
    }

    /// Its lock, to change it.
    pub fn lock_mut(&mut self) -> Option<&mut Lock> {
        // Asked first, because a borrow that is given back can't end early.
        if self.door().is_some() {
            return self.door_mut().map(|door| &mut door.lock);
        }
        self.placeable_mut().map(|placeable| &mut placeable.lock)
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::SetLocked, |ctx: &mut Ctx<'_>, target: ObjectId, locked: bool| {
        if let Some(lock) = ctx.world.objects.get_mut(target).and_then(Object::lock_mut) {
            lock.locked = locked;
        }
    });
    table.add(Action::GetLocked, |ctx: &mut Ctx<'_>, target: ObjectId| of(ctx, target).is_some_and(|lock| lock.locked));
    // K1 0x0053ba10 has the rest.
    table.add(Action::GetLockKeyRequired, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).is_some_and(|lock| lock.key_required)
    });
    table.add(Action::GetLockKeyTag, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).map(|lock| lock.key.clone()).unwrap_or_default()
    });
    table.add(Action::GetLockLockable, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).is_some_and(|lock| lock.lockable)
    });
    table.add(Action::GetLockUnlockDC, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).map_or(0, |lock| i32::from(lock.open_dc))
    });
    table.add(Action::GetLockLockDC, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).map_or(0, |lock| i32::from(lock.close_dc))
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, target: ObjectId) -> Option<&'a Lock> {
    ctx.world.objects.get(target)?.lock()
}
