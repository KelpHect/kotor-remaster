//! What the module and containers hear of items.

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::area::{self, Arrival};
use crate::event;
use crate::object::Hook;
use crate::script::Ctx;
use crate::world::World;

/// Something about an item that an object hears of.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "ItemSignal")]
pub enum Signal {
    /// The module: a creature has an item.
    Acquired {
        /// The item.
        item: ObjectId,
        /// The creature.
        by: ObjectId,
    },
    /// The module: a creature doesn't have an item any more.
    Lost {
        /// The item.
        item: ObjectId,
    },
    /// The module: somebody has used an item.
    Activated {
        /// The item.
        item: ObjectId,
        /// Who.
        by: ObjectId,
        /// On whom.
        target: ObjectId,
        /// Where.
        place: Vec3,
    },
    /// The module: somebody has put on an item.
    PutOn {
        /// The item.
        item: ObjectId,
    },
    /// A container: something was put into it or taken out. Whoever did it has sent the signal.
    Disturbed {
        /// The item.
        item: ObjectId,
        /// Whether it is in there now.
        was_added: bool,
    },
    /// The belongings of somebody dead: they lie in the area now.
    Appears,
}

/// What the module remembers of the last signals about items. Scripts read it with `GetModuleItemAcquired` and the like,
/// also long after.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "ItemNews")]
pub struct News {
    /// The item that somebody got.
    pub acquired: ObjectId,
    /// Who has it now. The action is called `GetModuleItemAcquiredFrom`, but it gives this (K1 0x004c5120).
    pub acquired_by: ObjectId,
    /// The item that somebody lost.
    pub lost: ObjectId,
    /// What `GetModuleItemLostBy` gives. The original never sets anything but the item itself.
    pub lost_by: ObjectId,
    /// The item that somebody put on.
    pub put_on: ObjectId,
    /// The item that somebody used.
    pub activated: ObjectId,
    /// Who used it.
    pub activator: ObjectId,
    /// On whom.
    pub target: ObjectId,
    /// Where.
    pub place: Vec3,
}

/// What a container remembers of the last change of its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "ItemDisturbance")]
pub struct Disturbance {
    /// Who changed them.
    pub by: ObjectId,
    /// The item.
    pub item: ObjectId,
    /// Whether it was put in, and not taken out.
    pub was_added: bool,
}

/// Lets an object hear of something before the next one has its turn.
pub(super) fn send(world: &mut World, caller: ObjectId, target: ObjectId, signal: Signal) {
    world.events.signal(world.clock.now(), caller, target, event::Signal::Item(signal));
}

/// The object remembers what it hears, and runs its script for it (K1 0x004c5120, 0x00587ba0).
pub(crate) fn hear(ctx: &mut Ctx<'_>, caller: ObjectId, target: ObjectId, signal: Signal) {
    let news = &mut ctx.world.module.news;
    let hook = match signal {
        Signal::Acquired { item, by } => {
            (news.acquired, news.acquired_by) = (item, by);
            Hook::AcquireItem
        }
        Signal::Lost { item } => {
            (news.lost, news.lost_by) = (item, caller);
            Hook::LoseItem
        }
        Signal::Activated { item, by, target, place } => {
            (news.activated, news.activator, news.target, news.place) = (item, by, target, place);
            Hook::ActivateItem
        }
        Signal::PutOn { item } => {
            news.put_on = item;
            Hook::EquipItem
        }
        Signal::Disturbed { item, was_added } => {
            if let Some(object) = ctx.world.objects.get_mut(target) {
                object.last.disturbance = Some(Disturbance { by: caller, item, was_added });
            }
            Hook::Disturbed
        }
        Signal::Appears => return area::enter(ctx.world, target, Arrival::Quiet),
    };
    ctx.run_hook(target, hook);
}
