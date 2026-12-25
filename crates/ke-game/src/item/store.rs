//! Shops.

use ke_formats::Game;
use ke_formats::objects::Utm;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::Slot;

use super::inventory::{
    Inventory, Stow, are_alike, carried, carried_mut, copy, discard, hand_over, item, item_mut, set_holder, split,
    stow, take_from, take_out,
};
use super::{Coin, cost, purse, purse_mut, wear};
use crate::content::Content;
use crate::object::Object;
use crate::world::World;

/// What only shops have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Store {
    /// What it has.
    pub goods: Inventory,
    /// How much of the price of an item it pays, in hundredths.
    pub mark_down: i32,
    /// How much of the price of an item it takes, in hundredths.
    pub mark_up: i32,
    /// What the last script that opened it added to `mark_down`.
    pub bonus_down: i32,
    /// What the last script that opened it added to `mark_up`.
    pub bonus_up: i32,
    /// Whether the player can buy something.
    pub sells: bool,
    /// Whether the player can sell something.
    pub buys: bool,
}

impl Store {
    /// What a template says about a shop. The goods come later.
    pub(crate) fn read(from: &Utm) -> Self {
        Self {
            mark_down: from.mark_down,
            mark_up: from.mark_up,
            sells: from.trades & 1 != 0,
            buys: from.trades & 2 != 0,
            ..Self::default()
        }
    }
}

/// Puts an item among the goods of a shop (K1 0x005c70c0). Gives back what is there now: the item, or the stack that it
/// joined. The dearest comes first, but only when an item is dearer than everything else; otherwise it gets in front of the
/// last one that costs more.
pub(super) fn shelve(world: &mut World, content: &Content, store: ObjectId, id: ObjectId) -> Option<ObjectId> {
    let price = |id: ObjectId| world.objects.get(id).map_or(0, |item| cost(world, item));
    let (new, goods) = (price(id), carried(world, store)?.items());
    if goods.first().is_none_or(|first| price(*first) <= new) {
        return stow(world, content, store, id, Stow { stacks: true, tells: false, is_new: true });
    }
    let place = goods.iter().rposition(|other| price(*other) > new)?;
    carried_mut(world, store)?.insert(place, id);
    Some(id)
}

/// Gives an item to a shop, which doesn't take what belongs to the story (K1 0x005c7610). What it has already of the kind
/// becomes one more, and what it never runs out of stays as it is.
pub(super) fn acquire(world: &mut World, content: &Content, store: ObjectId, id: ObjectId) -> Option<ObjectId> {
    let object = world.objects.get(id).filter(|object| !object.plot)?;
    let holder = object.item()?.holder;
    let tag = object.tag().clone();
    take_from(world, content, holder, id);
    let goods = carried(world, store)?.items();
    let has_tag = |other: &&ObjectId| world.objects.get(**other).is_some_and(|object| *object.tag() == tag);
    let same = goods.iter().find(has_tag).copied().filter(|other| {
        let (Some(a), Some(b)) = (world.objects.get(*other), world.objects.get(id)) else { return false };
        are_alike(a, b)
    });
    if let Some(same) = same {
        if let Some(stack) = item_mut(world, same).filter(|stack| !stack.endless) {
            stack.count = stack.count.wrapping_add(1);
        }
        discard(world, id);
        return Some(same);
    }
    set_holder(world, id, store, true, None);
    shelve(world, content, store, id)
}

/// What the shop takes for an item (K1 0x006c0790).
pub fn price(world: &World, store: ObjectId, id: ObjectId) -> u32 {
    let mark = world.objects.get(store).and_then(|store| store.store()).map(|store| store.mark_up + store.bonus_up);
    of_cost(world, id, mark)
}

/// What the shop pays for an item (K1 0x006c07f0).
pub fn offer(world: &World, store: ObjectId, id: ObjectId) -> u32 {
    let mark = world.objects.get(store).and_then(|store| store.store()).map(|store| store.mark_down + store.bonus_down);
    of_cost(world, id, mark)
}

fn of_cost(world: &World, id: ObjectId, mark: Option<i32>) -> u32 {
    let (Some(item), Some(mark)) = (world.objects.get(id), mark) else { return 0 };
    (mark as u32).wrapping_mul(cost(world, item) as u32) / 100
}

/// The party buys one of an item (K1 0x006c0be0, 0x005c6f70). Whether it had the money.
pub(super) fn buy(world: &mut World, content: &Content, store: ObjectId, id: ObjectId) -> bool {
    let buyer = world.party.player;
    let price = price(world, store, id);
    let has = purse(world, buyer).map_or(0, |purse| purse.credits);
    let part = world.objects.get(store).and_then(|store| store.store());
    let is_on_offer = part.is_some_and(|store| store.sells && store.goods.contains(id));
    let Some(goods) = item(world, id).filter(|_| is_on_offer && has as u32 >= price) else { return false };
    let (is_endless, count) = (goods.endless, goods.count);
    let one = if is_endless {
        copy(world, id, 1).inspect(|new| {
            if let Some(new) = item_mut(world, *new) {
                new.endless = false;
            }
        })
    } else if count > 1 {
        split(world, id, 1)
    } else {
        take_out(world, store, id).then_some(id)
    };
    let Some(one) = one else { return false };
    if let Some(purse) = purse_mut(world, buyer) {
        purse.take(Coin::Credits, price as i32);
    }
    hand_over(world, content, one, store, buyer, true);
    true
}

/// K2: what the leader wears and could sell without taking it off before, by its places (K2 0x008b5510).
pub(super) fn worn(world: &World, content: &Content) -> Vec<ObjectId> {
    use Slot::{CreatureBite, CreatureHide, CreatureLeft, CreatureRight};
    let leader = world.objects.get(world.party.leader()).and_then(Object::creature);
    let leader = leader.filter(|_| content.game() == Game::K2);
    let worn = leader.into_iter().flat_map(|leader| leader.goods.worn.iter());
    let goods = worn.filter(|(slot, _)| ![CreatureBite, CreatureHide, CreatureLeft, CreatureRight].contains(slot));
    goods.map(|(_, id)| id).collect()
}

/// The party sells one of an item (K1 0x006c0d80, K2 0x008b61c0). Whether the shop took it.
pub(super) fn sell(world: &mut World, content: &Content, store: ObjectId, id: ObjectId) -> bool {
    let seller = world.party.player;
    let is_worn = worn(world, content).contains(&id);
    let is_there = is_worn || carried(world, seller).is_some_and(|items| items.contains(id));
    let is_wanted = world.objects.get(store).and_then(|store| store.store()).is_some_and(|store| store.buys);
    let is_for_sale = world.objects.get(id).is_some_and(|item| is_there && is_wanted && !item.plot);
    let offer = offer(world, store, id);
    let id = if is_worn && is_for_sale {
        let leader = world.party.leader();
        wear::take_off(world, content, leader, id, true).unwrap_or(id)
    } else {
        id
    };
    let Some(count) = item(world, id).filter(|_| is_for_sale).map(|item| item.count) else { return false };
    let Some(one) = (if count > 1 { split(world, id, 1) } else { Some(id) }) else { return false };
    if let Some(purse) = purse_mut(world, seller) {
        purse.add(Coin::Credits, offer as i32);
    }
    acquire(world, content, store, one);
    true
}
