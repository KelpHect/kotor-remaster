//! What creatures do about items, one thing after the other.

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::Slot;

use super::inventory::{self, item, split};
use super::{Coin, base, choice, kind, purse_mut, wear};
use crate::area::{self, Arrival};
use crate::object::Object;
use crate::script::Ctx;
use crate::task::{Progress, Task};
use crate::world::World;

/// Something a creature does with an item.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "ItemOrder")]
pub enum Order {
    /// Put it on.
    PutOn {
        /// The item.
        item: ObjectId,
        /// Where. A weapon can end up in the other hand.
        slot: Slot,
    },
    /// Take it off.
    TakeOff {
        /// The item.
        item: ObjectId,
    },
    /// Pick it up from the ground.
    PickUp {
        /// The item.
        item: ObjectId,
    },
    /// Put it on the ground.
    PutDown {
        /// The item.
        item: ObjectId,
        /// Where.
        place: Vec3,
    },
    /// Give it to a creature or put it into a container.
    Give {
        /// The item.
        item: ObjectId,
        /// Who gets it.
        to: ObjectId,
        /// How many of them. Without a number it is all.
        count: Option<i32>,
    },
    /// Take it from a creature or out of a container.
    Take {
        /// The item.
        item: ObjectId,
        /// Who has it.
        from: ObjectId,
    },
    /// K2: change the weapons for those of the second set.
    SwitchWeapons,
}

/// Lets a creature put on an item when its turn for that comes (K1 0x004f0420). Another order for the same item or place is
/// forgotten.
pub(super) fn put_on(world: &mut World, who: ObjectId, item: ObjectId, slot: Slot) {
    let Some(object) = world.objects.get_mut(who).filter(|object| object.commandable) else { return };
    let is_worn = object.creature().is_none_or(|creature| creature.goods.worn.slot_of(item).is_some());
    if is_worn && matches!(slot, Slot::Head | Slot::Body | Slot::RightWeapon | Slot::LeftWeapon) {
        return;
    }
    let is_old = |task: &Task| matches!(task, Task::Item(Order::PutOn { item: old, slot: place }) if *place == slot || *old == item);
    object.tasks.replace_or_push(is_old, Task::Item(Order::PutOn { item, slot }));
}

/// Lets a creature take off an item when its turn for that comes (K1 0x004f06d0).
pub(super) fn take_off(world: &mut World, who: ObjectId, item: ObjectId) {
    let Some(object) = world.objects.get_mut(who).filter(|object| object.commandable) else { return };
    let is_old = |task: &Task| matches!(task, Task::Item(Order::TakeOff { item: old }) if *old == item);
    object.tasks.replace_or_push(is_old, Task::Item(Order::TakeOff { item }));
}

/// Works on an order.
pub(crate) fn work(ctx: &mut Ctx<'_>, who: ObjectId, order: &Order) -> Progress {
    let (world, content) = (&mut *ctx.world, ctx.content);
    match *order {
        Order::PutOn { item, slot } => {
            wear::put_on(world, content, who, item, slot);
        }
        Order::TakeOff { item } => {
            wear::take_off(world, content, who, item, true);
        }
        Order::PickUp { item: id } => {
            // Somebody else may have been faster.
            if item(world, id).is_some_and(|item| !item.holder.is_valid()) {
                inventory::hand_over(world, content, id, ObjectId::INVALID, who, true);
            }
        }
        Order::PutDown { item, place } => {
            if inventory::take_from(world, content, who, item) {
                world.objects.set_position(item, place);
                area::enter(world, item, Arrival::New);
            }
        }
        Order::Give { item, to, count } => give(ctx, who, item, to, count),
        Order::Take { item, from } => {
            inventory::hand_over(world, content, item, from, who, true);
        }
        Order::SwitchWeapons => choice::switch_weapons(world, content, who),
    }
    Progress::Over
}

/// K1 0x0057b6a0. What is only counted is counted once less, before it goes over as an item.
fn give(ctx: &mut Ctx<'_>, who: ObjectId, id: ObjectId, to: ObjectId, count: Option<i32>) {
    let (world, content) = (&mut *ctx.world, ctx.content);
    if !world.objects.contains(to) {
        return;
    }
    let Some(given) = item(world, id) else { return };
    let (kind, amount) = (base(content, given).map(|base| base.item_type), given.count);
    if kind == Some(kind::CREDITS)
        && let Some(purse) = purse_mut(world, who)
    {
        purse.take(Coin::Credits, amount);
    }
    let part = count.and_then(|count| split(world, id, count)).unwrap_or(id);
    let holder = item(world, part).map(|item| item.holder).unwrap_or_default();
    inventory::hand_over(world, content, part, holder, to, kind != Some(kind::CREDITS));
}

/// Adds an order to the tasks of an object that takes any.
pub(super) fn add(world: &mut World, who: ObjectId, order: Order) {
    if let Some(object) = world.objects.get_mut(who).filter(|object: &&mut Object| object.commandable) {
        object.tasks.push(Task::Item(order));
    }
}
