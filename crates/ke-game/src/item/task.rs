//! What creatures do about items, one thing after the other.

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::Slot;

use super::inventory::{self, item, split};
use super::mine::{self, Laying};
use super::usage::{self, Usage};
use super::{Coin, base, choice, kind, purse_mut, wear};
use crate::animation::{self, Animation};
use crate::area::{self, Arrival};
use crate::clock::Time;
use crate::combat::{self, Assault};
use crate::content::Content;
use crate::messages::tell;
use crate::movement::{self, Gait, Line, Walk};
use crate::object::Object;
use crate::object::reach::{self, Reach};
use crate::party::summary;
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
        /// Whether the creature has already reached down for it.
        has_stooped: bool,
    },
    /// Put it on the ground.
    PutDown {
        /// The item.
        item: ObjectId,
        /// Where.
        place: Vec3,
        /// Whether the creature has already reached down with it.
        has_stooped: bool,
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
    /// Use a power of it.
    Use(Usage),
    /// Lay the mine that it is.
    Lay(Laying),
}

impl Order {
    /// The number of the action that scripts take it for, if they know it (K1 0x0057a2b0).
    pub(crate) fn action(&self) -> Option<i32> {
        match self {
            Self::PickUp { .. } => Some(1),
            Self::PutDown { .. } => Some(2),
            Self::Lay(_) => Some(12),
            Self::Use(_) => Some(19),
            Self::SwitchWeapons => Some(44),
            _ => None,
        }
    }
}

/// The texts that say why nobody changes armor in a fight.
pub(super) const NO_ARMOR_ON: u32 = 1506;
const NO_ARMOR_OFF: u32 = 1507;

/// Whether somebody has a fight of his own, and not only one near by.
pub(super) fn is_fighting(world: &World, who: ObjectId) -> bool {
    combat::state(&world.objects, who).and_then(|state| state.alert).is_some_and(|alert| alert.is_involved)
}

/// When somebody who fights puts something on or takes it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum When {
    /// In his next round, of which it takes a part.
    InRound,
    /// As soon as he has done his other tasks. The player does that on a page, while the time stands still.
    AtOnce,
}

fn dress(world: &mut World, who: ObjectId, when: When, is_old: impl Fn(&Task) -> bool, order: Order) {
    if when == When::InRound && is_fighting(world, who) {
        combat::enlist_first(world, who, is_old, Task::Item(order));
    } else if let Some(object) = world.objects.get_mut(who) {
        object.tasks.replace_or_push(is_old, Task::Item(order));
    }
}

/// Lets a creature put on an item when its turn for that comes (K1 0x004f0420). Another order for the same item or place is
/// forgotten.
pub(super) fn put_on(world: &mut World, content: &Content, who: ObjectId, item: ObjectId, slot: Slot, when: When) {
    if slot == Slot::Body && is_fighting(world, who) {
        return tell(world, content, who, NO_ARMOR_ON, &[]);
    }
    let Some(object) = world.objects.get(who).filter(|object| object.commandable) else { return };
    let is_worn = object.creature().is_none_or(|creature| creature.goods.worn.slot_of(item).is_some());
    if is_worn && matches!(slot, Slot::Head | Slot::Body | Slot::RightWeapon | Slot::LeftWeapon) {
        return;
    }
    let is_old = |task: &Task| matches!(task, Task::Item(Order::PutOn { item: old, slot: place }) if *place == slot || *old == item);
    dress(world, who, when, is_old, Order::PutOn { item, slot });
}

/// Lets a creature take off an item when its turn for that comes (K1 0x004f06d0).
pub(super) fn take_off(world: &mut World, content: &Content, who: ObjectId, item: ObjectId, when: When) {
    let worn = world.objects.get(who).and_then(Object::creature).map(|creature| &creature.goods.worn);
    if worn.is_some_and(|worn| worn.get(Slot::Body) == Some(item)) && is_fighting(world, who) {
        return tell(world, content, who, NO_ARMOR_OFF, &[]);
    }
    if world.objects.get(who).is_some_and(|object| object.commandable) {
        let is_old = |task: &Task| matches!(task, Task::Item(Order::TakeOff { item: old }) if *old == item);
        dress(world, who, when, is_old, Order::TakeOff { item });
    }
}

/// Works on an order, which was at the front of the tasks first at `begun`.
pub(crate) fn work(ctx: &mut Ctx<'_>, who: ObjectId, order: &mut Order, begun: Time) -> Progress {
    if let Order::Use(usage) = order {
        return usage::work(ctx, who, usage, begun);
    }
    if !can_reach(ctx, who, order) {
        return Progress::Over;
    }
    let (world, content) = (&mut *ctx.world, ctx.content);
    match *order {
        Order::PutOn { item, slot } => {
            wear::put_on(world, content, who, item, slot);
        }
        Order::TakeOff { item } => {
            wear::take_off(world, content, who, item, true);
        }
        Order::PickUp { item: id, .. } => {
            // Somebody else may have been faster.
            if item(world, id).is_some_and(|item| !item.holder.is_valid()) {
                inventory::hand_over(world, content, id, ObjectId::INVALID, who, false);
            }
        }
        Order::PutDown { item, place, .. } => {
            if inventory::take_from(world, content, who, item) {
                world.objects.set_position(item, place);
                area::enter(world, item, Arrival::New);
            }
        }
        Order::Give { item, to, count } => give(ctx, who, item, to, count),
        Order::Take { item, from } => {
            let is_creature = world.objects.get(who).is_some_and(|object| object.creature().is_some());
            if inventory::hand_over(world, content, item, from, who, true).is_some()
                && is_creature
                && world.party.contains(from)
            {
                summary::note(world, summary::News::ItemLost);
            }
        }
        Order::SwitchWeapons => {
            // Whoever fights goes on with that (K2 0x005df920).
            let opponent = combat::clear_orders(world, who);
            choice::switch_weapons(world, content, who);
            if let Some(opponent) = opponent {
                combat::order_attack(ctx, who, Assault::on(opponent));
            }
        }
        Order::Lay(laying) => mine::work(ctx, who, laying),
        Order::Use(_) => {}
    }
    Progress::Over
}

/// Whether a creature can lay its hand on what an order is about. For something on the ground it goes there first and
/// reaches down, and the order waits behind that (K1 0x00517410, 0x00513830).
fn can_reach(ctx: &mut Ctx<'_>, who: ObjectId, order: &Order) -> bool {
    /// How near it has to be, in metres.
    const REACH: f32 = 1.1;
    /// From this distance on it runs.
    const FAR: f32 = 2.0;
    let position = |id: ObjectId| ctx.world.objects.get(id).map(Object::position);
    let mut again = order.clone();
    let (place, stoop, has_stooped) = match &mut again {
        Order::PickUp { item, has_stooped } => (position(*item), Animation::GET_LOW, has_stooped),
        Order::PutDown { place, has_stooped, .. } => {
            let stoop = if place.z > 1.0 { Animation::GET_MIDDLE } else { Animation::GET_LOW };
            (Some(*place), stoop, has_stooped)
        }
        Order::Give { to, .. } => {
            let to = *to;
            return can_hand_over(ctx, who, to, again);
        }
        _ => return true,
    };
    let (Some(place), Some(from)) = (place, position(who)) else { return false };
    let away = from.distance(place);
    if away <= REACH && *has_stooped {
        return true;
    }
    let object = if let Order::PickUp { item, .. } = order { Some(*item) } else { None };
    if object.is_none()
        && let Some(creature) = ctx.world.objects.get_mut(who)
    {
        let ahead = (place - from).truncate();
        creature.orientation = ahead.try_normalize().map_or(creature.orientation, |ahead| ahead.extend(0.0));
    }
    let face = object.map(Task::FaceObject);
    let steps = if away > REACH {
        let beside = place + (from - place).normalize_or_zero();
        let goal = match object {
            Some(_) => movement::safe_place(ctx.world, ctx.content, who, beside, 0.5, Line::Free).unwrap_or(place),
            None => beside,
        };
        let is_led = ctx.world.party.leader() == who;
        let gait = if away < FAR && !is_led { Gait::Walk } else { Gait::Run };
        [Some(Task::Walk(Walk::to(goal).at(gait))), face]
    } else {
        *has_stooped = true;
        [face, Some(Task::Animate(animation::Task { seconds: 1.5, ..animation::Task::new(stoop) }))]
    };
    if let Some(creature) = ctx.world.objects.get_mut(who) {
        creature.tasks.push_front(Task::Item(again));
        steps.into_iter().rev().flatten().for_each(|step| creature.tasks.push_front(step));
    }
    false
}

/// Whether a creature stands where it can give something to another one or put it into a container. Otherwise it runs there
/// first (K1 0x0057b6a0).
fn can_hand_over(ctx: &mut Ctx<'_>, who: ObjectId, to: ObjectId, order: Order) -> bool {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let is_creature = world.objects.get(who).is_some_and(|object| object.creature().is_some());
    if !is_creature || reach::is_there(world, content, who, to, 0.0) {
        return true;
    }
    let Some(Reach { place, range }) = Reach::of(world, content, who, to) else { return false };
    if let Some(creature) = world.objects.get_mut(who) {
        creature.tasks.push_front(Task::Item(order));
        creature.tasks.push_front(Task::FaceObject(to));
        creature.tasks.push_front(Task::Walk(Walk::to(place).within(range).toward(to).at(Gait::Run)));
    }
    false
}

/// K1 0x0057b6a0. What is only counted is counted once less, before it goes over as an item. The player hears of what the
/// party gets.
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
    let name = super::name(world, content, part);
    inventory::hand_over(world, content, part, holder, to, kind != Some(kind::CREDITS));
    if world.party.contains(to) {
        summary::note(world, summary::News::ItemReceived(name));
    }
}

/// Adds an order to the tasks of an object that takes any.
pub(super) fn add(world: &mut World, who: ObjectId, order: Order) {
    if let Some(object) = world.objects.get_mut(who).filter(|object: &&mut Object| object.commandable) {
        object.tasks.push(Task::Item(order));
    }
}
