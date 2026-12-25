//! Who has what, and how it changes hands.

use ke_formats::gff::Gender;
use ke_formats::objects::{Source, Uti};
use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_reflect::Reflect;

use super::signal::{self, Signal};
use super::{Coin, Item, base, kind, purse_mut, wear};
use crate::content::Content;
use crate::object::{Object, ObjectType, template};
use crate::world::World;

/// Items in the order in which scripts find them.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Inventory {
    items: Vec<ObjectId>,
    /// How many items `GetFirstItemInInventory` and `GetNextItemInInventory` have given.
    cursor: u16,
}

impl Inventory {
    /// The items.
    pub fn items(&self) -> &[ObjectId] {
        &self.items
    }

    /// Whether the item is in it.
    pub fn contains(&self, item: ObjectId) -> bool {
        self.items.contains(&item)
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The next item for a script that goes through all of them (K1 0x00549b50). Every inventory has one place for this,
    /// so an item that is added or taken away during a loop shifts it.
    pub(super) fn next(&mut self, from_start: bool) -> Option<ObjectId> {
        if from_start {
            self.cursor = 0;
        }
        let item = self.items.get(usize::from(self.cursor)).copied();
        self.cursor = self.cursor.wrapping_add(1);
        item
    }

    /// Puts an item in front of what is at `place`.
    pub(super) fn insert(&mut self, place: usize, item: ObjectId) {
        self.items.insert(place, item);
    }

    /// Gives every item the number that `new` has for it.
    pub(super) fn renumber(&mut self, new: impl Fn(ObjectId) -> ObjectId) {
        for item in &mut self.items {
            *item = new(*item);
        }
    }

    fn remove(&mut self, item: ObjectId) -> bool {
        let before = self.items.len();
        self.items.retain(|other| *other != item);
        self.items.len() != before
    }
}

/// What somebody carries: a creature, a container or a shop. Members of the party have one inventory together
/// (K1 0x004ef770).
pub fn carried(world: &World, who: ObjectId) -> Option<&Inventory> {
    let object = world.objects.get(who)?;
    if world.party.contains(who) {
        return Some(&world.supplies.items);
    }
    if let Some(creature) = object.creature() {
        Some(&creature.goods.carried)
    } else if let Some(placeable) = object.placeable() {
        Some(&placeable.contents.items)
    } else {
        object.store().map(|store| &store.goods)
    }
}

/// What somebody carries, to change it.
pub(super) fn carried_mut(world: &mut World, who: ObjectId) -> Option<&mut Inventory> {
    if world.party.contains(who) && world.objects.contains(who) {
        return Some(&mut world.supplies.items);
    }
    let object = world.objects.get_mut(who)?;
    match object.object_type() {
        ObjectType::Creature => object.creature_mut().map(|creature| &mut creature.goods.carried),
        ObjectType::Placeable => object.placeable_mut().map(|placeable| &mut placeable.contents.items),
        _ => object.store_mut().map(|store| &mut store.goods),
    }
}

/// The part of an item, when it is one.
pub(super) fn item(world: &World, id: ObjectId) -> Option<&Item> {
    world.objects.get(id)?.item()
}

/// The part of an item, to change it.
pub(super) fn item_mut(world: &mut World, id: ObjectId) -> Option<&mut Item> {
    world.objects.get_mut(id)?.item_mut()
}

/// A new item. Nobody has it and it lies nowhere. There is none when its template is missing.
pub(super) fn make(world: &mut World, content: &Content, source: &Source<Uti>) -> Option<ObjectId> {
    let mut object = template::item(content.source(source)?, content);
    if let Source::Template(name) = source {
        object.template = *name;
    }
    Some(world.add(object))
}

/// Money as an item.
pub(super) fn make_credits(world: &mut World, content: &Content, amount: i32) -> Option<ObjectId> {
    let id = make(world, content, &Source::Template(ResRef::new("g_i_credits001")?))?;
    item_mut(world, id)?.count = amount;
    Some(id)
}

/// Lets an item stop existing without a word to anybody.
pub(super) fn discard(world: &mut World, id: ObjectId) {
    world.turns.remove(id);
    world.objects.remove(id);
}

/// Everything that somebody carries or wears stops existing with him. What is seen of his clothes stays on the body.
pub(super) fn discard_all(world: &mut World, who: ObjectId) {
    if world.party.contains(who) {
        return;
    }
    let mut items = carried_mut(world, who).map(std::mem::take).unwrap_or_default().items;
    if let Some(creature) = world.objects.get_mut(who).and_then(Object::creature_mut) {
        items.extend(std::mem::take(&mut creature.goods.worn).iter().map(|(_, item)| item));
    }
    for item in items {
        discard(world, item);
    }
}

/// How many of a kind fit on one stack.
pub(super) fn most_in_stack(content: &Content, item: &Item) -> i32 {
    base(content, item).map_or(1, |base| base.stack.into())
}

/// Whether two items are the same as far as a stack is concerned (K1 0x00553cf0, K2 0x00604710). What is left behind on
/// death doesn't count, and an item keeps its own mark when others join it.
pub(super) fn are_alike(one: &Object, other: &Object) -> bool {
    let (Some(a), Some(b)) = (one.item(), other.item()) else { return false };
    a.upgrades == b.upgrades
        && a.properties.len() == b.properties.len()
        && one.plot == other.plot
        && a.charges == b.charges
        && a.base == b.base
        && a.stolen == b.stolen
        && (a.model, a.texture) == (b.model, b.texture)
        && one.tag() == other.tag()
        && one.name == other.name
        && a.properties.iter().zip(&b.properties).all(|(a, b)| a.is_like(b))
}

/// Puts one item on the stack of another. Whether nothing is left of it (K1 0x00553f90).
fn merge(world: &mut World, content: &Content, stack: ObjectId, id: ObjectId) -> bool {
    let (Some(one), Some(other)) = (world.objects.get(stack), world.objects.get(id)) else { return false };
    let (Some(a), Some(b)) = (one.item(), other.item()) else { return false };
    if !are_alike(one, other) {
        return false;
    }
    let (most, sum) = (most_in_stack(content, a), a.count.wrapping_add(b.count));
    let left = (sum - most).max(0);
    if let Some(stack) = item_mut(world, stack) {
        stack.count = sum - left;
    }
    if let Some(rest) = item_mut(world, id) {
        rest.count = left;
    }
    left == 0
}

/// Takes some of a stack as an item of its own (K1 0x0055f280, 0x0055d950). There is none when nothing would be left of
/// the stack. It isn't marked as important for the story, stolen or new, whatever the stack is.
pub(super) fn split(world: &mut World, id: ObjectId, count: i32) -> Option<ObjectId> {
    let stack = item_mut(world, id).filter(|stack| count > 0 && count < stack.count)?;
    stack.count -= count;
    copy(world, id, count)
}

/// Another item like this one, that nobody carries yet although it already names its holder.
pub(super) fn copy(world: &mut World, id: ObjectId, count: i32) -> Option<ObjectId> {
    let mut object = world.objects.get(id)?.clone();
    object.plot = false;
    let item = object.item_mut()?;
    (item.count, item.stolen, item.is_new) = (count, false, false);
    (item.droppable, item.stealable) = (true, true);
    Some(world.add(object))
}

/// How an item goes into an inventory.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stow {
    /// It may join a stack of others like it.
    pub stacks: bool,
    /// The module hears of it already now.
    pub tells: bool,
    /// The inventory shows it as new.
    pub is_new: bool,
}

/// Puts an item into the inventory of somebody (K1 0x0055d330, K2 0x00605090). Gives back what is there now: the item, or
/// the stack that it joined. Money and Pazaak cards are only counted, and nothing of the item is left.
///
/// Things that belong to the party are ordered by kind and name. Everybody else finds the newest first.
pub(super) fn stow(world: &mut World, content: &Content, who: ObjectId, id: ObjectId, how: Stow) -> Option<ObjectId> {
    if is_counted(world, content, who, id) {
        discard(world, id);
        return None;
    }
    let others = carried(world, who)?.items().to_vec();
    if how.stacks {
        let (wanted, look) = item(world, id).map(|item| (item.base, item.model))?;
        for other in &others {
            let fits = item(world, *other).is_some_and(|item| (item.base, item.model) == (wanted, look));
            if fits && merge(world, content, *other, id) {
                discard(world, id);
                if let Some(holder) = item(world, *other).map(|item| item.holder) {
                    set_holder(world, *other, holder, how.tells, None);
                }
                // K2 counts one more new item, but forgets to mark the stack.
                if how.is_new && content.game() == Game::K1 {
                    item_mut(world, *other)?.is_new = true;
                }
                return Some(*other);
            }
        }
    }
    let place = if world.party.contains(who) {
        let place = place_in_order(world, content, &others, id, how.stacks);
        set_holder(world, id, world.party.player, how.tells, None);
        place
    } else {
        0
    };
    carried_mut(world, who)?.items.insert(place, id);
    if how.is_new {
        item_mut(world, id)?.is_new = true;
    }
    Some(id)
}

/// Counts what is no item any more once somebody has it: money, Pazaak cards, components and chemicals. The others keep
/// theirs as items.
fn is_counted(world: &mut World, content: &Content, who: ObjectId, id: ObjectId) -> bool {
    let is_creature = world.objects.get(who).is_some_and(|object| object.creature().is_some());
    let Some(item) = item(world, id).filter(|_| is_creature) else { return false };
    let (count, look, kind) = (item.count, item.model, base(content, item).map(|base| base.item_type));
    let coin = match (kind, content.game()) {
        (Some(kind::CREDITS), _) => Coin::Credits,
        (Some(kind::CHEMICALS), Game::K2) => Coin::Chemicals,
        (Some(kind::COMPONENTS), Game::K2) => Coin::Components,
        (Some(kind::PAZAAK_CARD), game) => {
            add_card(world, content, who, card(game, look), count);
            return true;
        }
        _ => return false,
    };
    if let Some(purse) = purse_mut(world, who) {
        purse.add(coin, count);
    }
    true
}

/// The number of the Pazaak card that an item with this look is (K1 0x004efb40, K2 0x0058aed0).
fn card(game: Game, look: u8) -> usize {
    match (game, look) {
        (Game::K1, _) | (Game::K2, 1..=18) => (usize::from(look) + 11) % 18,
        (Game::K2, 19) => 22,
        (Game::K2, 20) => 19,
        (Game::K2, 21) => 18,
        (Game::K2, 22) => 20,
        (Game::K2, 23) => 21,
        (Game::K2, _) => 0,
    }
}

/// Adds cards to the party's collection. The first one comes with the deck.
fn add_card(world: &mut World, content: &Content, who: ObjectId, card: usize, count: i32) {
    if let Some(cards) = world.supplies.cards.get_mut(card) {
        *cards = cards.wrapping_add(count);
    }
    let has_deck = carried(world, who).is_some_and(|inventory| {
        inventory
            .items()
            .iter()
            .filter_map(|id| item(world, *id))
            .any(|item| base(content, item).is_some_and(|base| base.item_type == kind::PAZAAK_DECK))
    });
    let deck = if has_deck { None } else { ResRef::new("g_i_pazsidebd001") };
    if let Some(deck) = deck.and_then(|deck| make(world, content, &Source::Template(deck))) {
        stow(world, content, who, deck, Stow { stacks: true, tells: false, is_new: true });
    }
}

/// Where an item belongs among the things of the party: before the first one with a later kind, or with the same kind and a
/// later name. When it isn't to join a stack, the original looks at the name alone.
fn place_in_order(world: &World, content: &Content, others: &[ObjectId], id: ObjectId, by_kind: bool) -> usize {
    let look = |id: ObjectId| {
        let object = world.objects.get(id)?;
        Some((object.item()?.base, content.words(&object.name, Gender::Male)))
    };
    let Some((kind, name)) = look(id) else { return others.len() };
    let is_later = |other: &ObjectId| {
        let Some((other_kind, other_name)) = look(*other) else { return false };
        if by_kind && kind != other_kind { kind < other_kind } else { name.as_bytes() < other_name.as_bytes() }
    };
    others.iter().position(is_later).unwrap_or(others.len())
}

/// Takes an item out of the inventory of somebody. It still names him as its holder.
pub(super) fn take_out(world: &mut World, who: ObjectId, id: ObjectId) -> bool {
    let was_there = carried_mut(world, who).is_some_and(|inventory| inventory.remove(id));
    if was_there && let Some(item) = item_mut(world, id) {
        item.is_new = false;
    }
    was_there
}

/// Makes somebody the holder of an item, and tells the module and the containers of it (K1 0x00553210).
///
/// `before` is who had it, when it has been taken from him already. The original tells the module twice of many items that
/// the player gets, and its scripts run twice for them.
pub(super) fn set_holder(world: &mut World, id: ObjectId, to: ObjectId, tells: bool, before: Option<ObjectId>) {
    let Some(old) = item(world, id).map(|item| item.holder) else { return };
    let module = world.module.object;
    if old == to {
        signal::send(world, id, module, Signal::Acquired { item: id, by: to });
        return;
    }
    let is_told_already = before.is_some_and(|before| before != old);
    let from = before.unwrap_or(old);
    let creature = |id: ObjectId| world.objects.get(id).is_some_and(|object| object.creature().is_some()).then_some(id);
    let thing = |id: ObjectId| world.objects.get(id).is_some_and(|object| object.placeable().is_some()).then_some(id);
    // Things that disappear when they are empty don't hear of it.
    let hears =
        |id: ObjectId| world.objects.get(id).and_then(Object::placeable).is_some_and(|thing| !thing.contents.vanishes);
    let (giver, source, taker, goal) = (creature(from), thing(from), creature(to), thing(to));
    let (source, goal) = (source.filter(|id| hears(*id)), goal.filter(|id| hears(*id)));
    let (source_giver, goal_taker) = (giver.or(thing(from)), taker.or(thing(to)));
    if giver != taker && !is_told_already {
        if giver.is_some() && tells {
            signal::send(world, id, module, Signal::Lost { item: id });
        }
        if taker == Some(world.party.player)
            && let Some(item) = item_mut(world, id)
        {
            (item.droppable, item.stealable) = (true, true);
        }
    }
    if tells {
        if let Some(taker) = taker {
            signal::send(world, id, module, Signal::Acquired { item: id, by: taker });
        }
        if let (Some(source), Some(by)) = (source, goal_taker) {
            signal::send(world, by, source, Signal::Disturbed { item: id, was_added: false });
        }
        if let (Some(goal), Some(by)) = (goal, source_giver) {
            signal::send(world, by, goal, Signal::Disturbed { item: id, was_added: true });
        }
    }
    if let Some(item) = item_mut(world, id) {
        item.holder = to;
    }
}

/// Takes an item away from a creature, also from its body, or from a container (K1 0x00510ef0, 0x00584ac0). Nobody has it
/// then. A shop has to take it out of its goods itself.
///
/// K1 lets an item that somebody wears join a stack in his inventory first and then goes on with the item, which is gone.
/// Here it stays the same item, as in K2 (0x005bdb60).
pub(super) fn take_from(world: &mut World, content: &Content, who: ObjectId, id: ObjectId) -> bool {
    if wear::is_worn(world, who, id) {
        wear::take_off(world, content, who, id, false);
    }
    let was_inside = take_out(world, who, id);
    let is_creature = world.objects.get(who).is_some_and(|object| object.creature().is_some());
    if !was_inside && !is_creature || item(world, id).is_none_or(|item| item.holder != who) {
        return false;
    }
    set_holder(world, id, ObjectId::INVALID, true, None);
    true
}

/// Lets a creature or container have an item that `from` has, or that lies somewhere (K1 0x005158e0, 0x00584b10). Gives
/// back what it has then: the item, or the stack that it joined.
///
/// `tells` is what the original calls feedback. The player's side then hears of the item once more. A container never hears
/// that a creature took something out of it in this way, because nobody has the item for a moment.
pub fn hand_over(
    world: &mut World,
    content: &Content,
    id: ObjectId,
    from: ObjectId,
    to: ObjectId,
    tells: bool,
) -> Option<ObjectId> {
    if item(world, id)?.holder != from {
        return None;
    }
    let is_creature = world.objects.get(to)?.creature().is_some();
    carried(world, to)?;
    let has_holder = world.objects.contains(from);
    if has_holder {
        take_from(world, content, from, id);
    } else {
        world.objects.unplace(id);
    }
    let how = Stow { stacks: true, tells: tells && is_creature, is_new: true };
    let kept = stow(world, content, to, id, how)?;
    let before = (has_holder && !is_creature).then_some(from);
    set_holder(world, kept, to, true, before);
    Some(kept)
}
