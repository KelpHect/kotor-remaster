use ke_formats::Game;
use ke_formats::objects::Lock as Written;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::LockGrade;
use ke_script::{Action, Text};

use super::Object;
use super::creature::player_level;
use crate::content::Content;
use crate::script::{Ctx, Table};
use crate::world::World;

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
    /// K2: whether no mine can break it.
    pub is_blast_proof: bool,
    /// How hard it is to open without the key.
    pub open_dc: u8,
    /// How hard it is to lock.
    pub close_dc: u8,
    /// K2: how hard it is, in steps.
    pub step: u8,
    /// K2: what comes to the step.
    pub step_modifier: i8,
    /// K2: the level of the player when the thing had its first heartbeat, for a lock that grows with the player.
    pub level: u8,
}

impl Lock {
    pub(crate) fn new(from: &Written, is_blast_proof: bool, content: &Content) -> Self {
        Self {
            locked: from.is_locked,
            lockable: from.is_lockable,
            key_required: from.key_required,
            key: content.encode(&from.key),
            uses_up_key: from.auto_remove_key,
            is_blast_proof,
            open_dc: from.open_dc,
            close_dc: from.close_dc,
            step: from.difficulty,
            step_modifier: from.difficulty_modifier,
            level: 0,
        }
    }

    /// How much a roll needs to open it without the key. In K2 that depends on how hard the game is.
    pub(crate) fn difficulty(&self, world: &World, content: &Content) -> u8 {
        match content.game() {
            Game::K1 => self.open_dc,
            Game::K2 => {
                let Self { step, step_modifier: modifier, open_dc: number, level, .. } = *self;
                LockGrade { step, modifier, number, level }.difficulty(world.combat.difficulty)
            }
        }
    }
}

/// Lets the lock of a thing in K2 grow with the player, once (K2 0x00617980, 0x005f4c00). Scripts keep the level in a global
/// number.
pub(crate) fn grow(world: &mut World, id: ObjectId) {
    let level = player_level(world);
    if let Some(lock) = world.objects.get_mut(id).and_then(Object::lock_mut).filter(|lock| lock.level == 0) {
        lock.level = level;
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
        of(ctx, target).map_or(0, |lock| i32::from(lock.difficulty(ctx.world, ctx.content)))
    });
    table.add(Action::GetLockLockDC, |ctx: &mut Ctx<'_>, target: ObjectId| {
        of(ctx, target).map_or(0, |lock| i32::from(lock.close_dc))
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, target: ObjectId) -> Option<&'a Lock> {
    ctx.world.objects.get(target)?.lock()
}
