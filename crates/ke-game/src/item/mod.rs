//! Items: what they are, who has them, what is worn, what it does, and money.
//!
//! An item is an object like any other. Whoever has it keeps its number in an [`Inventory`] or in [`Worn`], and the item
//! knows its holder. The functions of [`inventory`] and [`wear`] change both together and tell the module of it, as the
//! original does. Nobody else writes to [`Item::holder`].

mod bench;
mod choice;
mod craft;
mod furnish;
mod handlers;
pub mod inventory;
mod loot;
mod mine;
mod screen;
mod signal;
pub mod store;
mod swoop;
mod task;
mod usage;
pub(crate) mod view;
pub mod wear;

use std::collections::BTreeMap;
use std::sync::Arc;

use ke_formats::ResRef;
use ke_formats::gff::{Gender, LocString};
use ke_formats::objects::{ItemProperty, Source, Uti};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{BaseItem, BaseItemId, ItemKey, RawProperty, Rules, Slot, item_price};

pub use craft::Craft;
pub(crate) use furnish::{Furnish, supply};
pub(crate) use handlers::{ACTIVATED, activated, give, give_credits, register};
pub use inventory::{Inventory, hand_over};
pub use loot::Contents;
pub(crate) use loot::let_go;
pub use mine::Laying;
pub(crate) use mine::charges;
pub use screen::{Screen, Workbench, close, open};
pub(crate) use screen::{obey, switch_weapons};
pub(crate) use signal::hear;
pub use signal::{Disturbance, News, Signal};
pub use store::Store;
pub use task::Order;
pub(crate) use task::work;
pub use usage::{Usage, order_use};
pub(crate) use usage::{Use, command_use, has_used, is_used_up};
pub(crate) use view::icon;
pub use view::{action, grenades};
pub use wear::{Look, Worn};
pub(crate) use wear::{restore, start_timers};

use inventory::Stow;

use crate::area;
use crate::clock::Time;
use crate::content::Content;
use crate::object::Object;
use crate::world::World;

/// The kinds of items that rules name directly, by the column `itemtype` of `baseitems.2da`.
pub(crate) mod kind {
    /// The credits in it join the money of whoever gets it.
    pub const CREDITS: u8 = 23;
    /// K2: something to read.
    pub const DATA_PAD: u8 = 24;
    /// A Pazaak card, which joins the party's collection.
    pub const PAZAAK_CARD: u8 = 42;
    /// The deck, in which the player finds the cards.
    pub const PAZAAK_DECK: u8 = 43;
    /// K2: chemicals, which are counted like money.
    pub const CHEMICALS: u8 = 50;
    /// K2: components, which are counted like money.
    pub const COMPONENTS: u8 = 51;
}

/// What only items have.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Item {
    /// The row in `baseitems.2da`.
    pub base: BaseItemId,
    /// Who has it: a creature, a container or a shop. Nobody has an item that lies in the area.
    pub holder: ObjectId,
    /// What is said about it. Items that are made alike share it.
    pub words: Arc<Words>,
    /// How many there are in one. Of credits it is the sum.
    pub count: i32,
    /// How many charges are left. A power says how many it needs.
    pub charges: u8,
    /// How many charges it has when it is new.
    pub max_charges: u8,
    /// Its price before a script or a shop changes it.
    pub cost: u32,
    /// Which of the models or icons of its kind it has.
    pub model: u8,
    /// Which texture it has, when it is worn as a body.
    pub texture: u8,
    /// What it does: first what somebody uses, then what works by itself.
    pub properties: Vec<Property>,
    /// K1: the upgrades that are built in, a bit for each row of `upgrade.2da`.
    pub upgrades: u32,
    /// K2: how good the parts can be that it takes. An item with 0 can't be changed.
    pub upgrade_level: u8,
    /// K2: the parts that are built in, by place, as rows of `upgrade.2da`.
    pub parts: [Option<i32>; 6],
    /// Whether everybody knows what it is.
    pub identified: bool,
    /// Whether it was stolen.
    pub stolen: bool,
    /// Whether it is left behind when its holder dies.
    pub droppable: bool,
    /// Whether it can be stolen.
    pub stealable: bool,
    /// Whether nobody may wear it, because a script says so.
    pub forbidden: bool,
    /// Whether the shop never runs out of it.
    pub endless: bool,
    /// Whether it is marked as new in the inventory.
    pub is_new: bool,
}

/// The descriptions of an item. Its name is that of the object.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "ItemWords")]
pub struct Words {
    /// While nobody knows what it is.
    pub unidentified: LocString,
    /// Otherwise.
    pub identified: LocString,
}

/// Something an item does.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "ItemProperty")]
pub struct Property {
    /// What that is, in the numbers of the template.
    pub what: RawProperty,
    /// The row of `iprp_paramtable.2da` that says what its second number means.
    pub parameter_table: u8,
    /// The row of `upgrade.2da` that has to be built in before it works, if there is one.
    pub upgrade: Option<u8>,
    /// K2: the place of the part that brought it, from 1.
    pub part: Option<u16>,
    /// Whether it can be used at the moment.
    pub ready: bool,
    /// How often it can still be used today, when that is limited.
    pub left_today: Option<u8>,
    /// When it was used, while it needs time to come back.
    pub used: Option<Time>,
}

impl Property {
    /// `itempropdef.2da`: it makes a power happen.
    pub const POWER: u16 = 10;

    fn new(from: &ItemProperty) -> Self {
        Self {
            what: RawProperty {
                name: from.property,
                subtype: from.subtype,
                cost_table: from.cost_table,
                cost_value: from.cost_value,
                param1_value: from.parameter_value,
            },
            parameter_table: from.parameter_table,
            upgrade: from.upgrade,
            part: from.k2_upgrade,
            ready: from.is_usable,
            left_today: Some(from.uses_per_day).filter(|uses| *uses != u8::MAX),
            used: None,
        }
    }

    /// Whether somebody has to use it: powers, tools for locks, mines and computer spikes (K1 0x00553900). Everything else
    /// works while the item is worn.
    pub fn is_used(&self) -> bool {
        matches!(self.what.name, Self::POWER | 37 | 46 | 53)
    }

    /// How often a day it can be used when it is fresh, for a power that has such a limit (K1 0x00555bf0).
    fn uses_per_day(&self) -> Option<u8> {
        match (self.what.name, self.what.cost_value) {
            (Self::POWER, value @ 8..=12) => Some(value as u8 - 7),
            _ => None,
        }
    }

    /// Whether another property is the same, for items that are to be put on one stack.
    fn is_like(&self, other: &Self) -> bool {
        self.what == other.what
            && self.parameter_table == other.parameter_table
            && self.upgrade == other.upgrade
            && self.left_today == other.left_today
    }
}

impl Default for Item {
    fn default() -> Self {
        // What the original has before it reads a template (K1 0x005530a0).
        Self {
            base: BaseItemId(0),
            holder: ObjectId::INVALID,
            words: Arc::default(),
            count: 1,
            charges: 50,
            max_charges: 50,
            cost: 0,
            model: 1,
            texture: 1,
            properties: Vec::new(),
            upgrades: 0,
            upgrade_level: 0,
            parts: [None; 6],
            identified: true,
            stolen: false,
            droppable: true,
            stealable: true,
            forbidden: false,
            endless: false,
            is_new: false,
        }
    }
}

impl Item {
    /// The item of a template or of a saved game (K1 0x0055fcd0, K2 0x00601740).
    pub(crate) fn read(from: &Uti) -> Self {
        let mut properties: Vec<Property> = from.properties.iter().map(Property::new).collect();
        // A stable sort: the original keeps two lists, each in the order of the file.
        properties.sort_by_key(|property| !property.is_used());
        for property in &mut properties {
            if property.what.name == Property::POWER && property.left_today.is_none() {
                (property.left_today, property.ready) = (property.uses_per_day(), true);
            }
        }
        Self {
            base: BaseItemId(u16::try_from(from.base_item).unwrap_or(u16::MAX)),
            holder: ObjectId::INVALID,
            words: Arc::new(Words {
                unidentified: from.description.clone(),
                identified: from.identified_description.clone(),
            }),
            count: from.stack_size.into(),
            charges: from.charges,
            max_charges: from.max_charges,
            cost: from.additional_cost,
            model: from.model_variation,
            texture: from.texture_variation,
            // An item that does nothing has no secret.
            identified: from.is_identified || properties.is_empty(),
            properties,
            upgrades: from.upgrades,
            upgrade_level: from.upgrade_level,
            parts: from.upgrade_slots,
            stolen: from.is_stolen,
            droppable: from.is_droppable,
            stealable: from.is_pickpocketable,
            forbidden: from.is_not_equippable,
            endless: false,
            is_new: from.is_new,
        }
    }

    /// The properties at work: the item's own, and those of the upgrades that are built in (K1 0x00553bb0).
    pub fn active(&self) -> impl Iterator<Item = &Property> {
        self.properties.iter().filter(|property| property.upgrade.is_none_or(|row| self.has_upgrade(row.into())))
    }

    /// K1: whether the upgrade in this row of `upgrade.2da` is built in.
    pub fn has_upgrade(&self, row: u16) -> bool {
        self.upgrades.checked_shr(row.into()).is_some_and(|bits| bits & 1 != 0)
    }

    /// The item as the rules see it.
    pub(crate) fn rule(&self, id: ObjectId, rules: &Rules) -> ke_rules::Item {
        let property = |entry: &Property| {
            let property = rules.property(&entry.what)?;
            Some(ke_rules::ItemProperty { property, upgrade: entry.upgrade })
        };
        ke_rules::Item {
            key: ItemKey(id.raw()),
            base: self.base,
            properties: self.properties.iter().filter_map(property).collect(),
            upgrades: self.upgrades,
        }
    }

    /// The part of the defence that its kind gives, when it is worn on the body (K1 0x00553cc0).
    fn armor(&self, base: Option<&BaseItem>) -> i32 {
        base.filter(|base| base.is_body).map_or(0, |base| base.defence.into())
    }
}

/// What the party has together, and what a script has changed for all items of a kind.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Supplies {
    /// The items that nobody wears. Every member of the party finds them as its own.
    pub items: Inventory,
    /// Money, components and chemicals.
    pub purse: Purse,
    /// How many of each Pazaak card, by the numbers of the original.
    pub cards: [i32; 23],
    /// By how much a script has made a kind of item dearer or cheaper.
    pub price_factors: BTreeMap<BaseItemId, f32>,
    /// What the player has before him: a container, a shop, a workbench.
    pub screen: Option<Screen>,
}

/// What is counted and not carried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Purse {
    /// Money.
    pub credits: i32,
    /// K2: what a workbench makes items of.
    pub components: i32,
    /// K2: what a lab makes items of.
    pub chemicals: i32,
}

/// The things of a [`Purse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coin {
    /// Money.
    Credits,
    /// K2: for the workbench.
    Components,
    /// K2: for the lab.
    Chemicals,
}

impl Purse {
    /// Nobody has more than this (K1 0x004edd90).
    pub const MOST: i32 = 999_999_999;

    /// How much there is.
    pub fn get(&self, coin: Coin) -> i32 {
        match coin {
            Coin::Credits => self.credits,
            Coin::Components => self.components,
            Coin::Chemicals => self.chemicals,
        }
    }

    /// Adds an amount, up to the most there can be (K1 0x004f3db0).
    pub fn add(&mut self, coin: Coin, amount: i32) {
        self.set(coin, self.get(coin).wrapping_add(amount));
    }

    /// Takes an amount away, or what there is (K1 0x004f3ed0).
    pub fn take(&mut self, coin: Coin, amount: i32) {
        self.set(coin, self.get(coin).wrapping_sub(amount).max(0));
    }

    fn set(&mut self, coin: Coin, amount: i32) {
        let place = match coin {
            Coin::Credits => &mut self.credits,
            Coin::Components => &mut self.components,
            Coin::Chemicals => &mut self.chemicals,
        };
        *place = amount.min(Self::MOST);
    }
}

/// What a creature has.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Goods {
    /// What it wears.
    pub worn: Worn,
    /// What it carries. The things of a member of the party are in [`Supplies`] instead.
    pub carried: Inventory,
    /// Its money. That of a member of the party is in [`Supplies`], too.
    pub purse: Purse,
    /// The row of `bodybag.2da` that says what is left where it dies. 0 leaves it to its appearance.
    pub body_bag: u8,
    /// Whether it puts on plain clothes when it joins the party, because it can't wear the armor of its template.
    pub needs_clothes: bool,
    /// Until when it can't use another item from the inventory, because it did so in a fight.
    pub rests_until: Option<Time>,
    /// Whether something that it has worn gives points back. It stays so, for looking after them costs little.
    pub restores: bool,
    /// How the item on its body looks. A dead body still shows it when the item is gone (K1 0x0060e010).
    pub clothes: Option<Look>,
    /// How the item on its head looks. It stays on the dead, too.
    pub mask: Option<Look>,
}

impl Goods {
    /// Gives every item the number that `new` has for it.
    pub fn renumber(&mut self, new: impl Fn(ObjectId) -> ObjectId) {
        self.worn.renumber(&new);
        self.carried.renumber(&new);
    }

    fn show(&mut self, slot: Slot, look: Option<Look>) {
        match slot {
            Slot::Body => self.clothes = look,
            Slot::Head => self.mask = look,
            _ => {}
        }
    }
}

/// The first item with this tag that somebody has: what he carries comes before what he wears (K1 0x0053a390). A shop shows
/// nothing, and neither does something that isn't a container.
pub fn find(world: &World, who: ObjectId, tag: &[u8]) -> Option<ObjectId> {
    let object = world.objects.get(who)?;
    if object.store().is_some() || object.placeable().is_some_and(|placeable| !placeable.contents.is_container) {
        return None;
    }
    let has_tag =
        |id: &ObjectId| world.objects.get(*id).is_some_and(|item| item.tag().as_bytes().eq_ignore_ascii_case(tag));
    belongings(world, who).find(has_tag)
}

/// Everything that somebody carries and wears, in that order. What a member of the party carries belongs to all of them.
pub fn belongings(world: &World, who: ObjectId) -> impl Iterator<Item = ObjectId> {
    let carried = inventory::carried(world, who).map(Inventory::items).unwrap_or_default();
    let worn = world.objects.get(who).and_then(Object::creature).map(|creature| creature.goods.worn.iter());
    carried.iter().copied().chain(worn.into_iter().flatten().map(|(_, item)| item))
}

/// The first item from a template that somebody carries or wears.
pub fn find_template(world: &World, who: ObjectId, template: ResRef) -> Option<ObjectId> {
    belongings(world, who).find(|id| world.objects.get(*id).is_some_and(|item| item.template == template))
}

/// How many items from a template somebody carries and wears, in all stacks together.
pub fn count_of(world: &World, who: ObjectId, template: ResRef) -> i32 {
    let items = belongings(world, who).filter_map(|id| world.objects.get(id));
    items.filter(|item| item.template == template).filter_map(|item| Some(item.item()?.count)).sum()
}

/// Takes one away from a stack. An item that is alone disappears before the next object has its turn (K1 0x0055ee10).
pub fn use_up(world: &mut World, id: ObjectId) {
    match world.objects.get_mut(id).and_then(Object::item_mut) {
        Some(item) if item.count > 1 => item.count -= 1,
        Some(_) => area::destroy_later(world, id, 0),
        None => {}
    }
}

/// The things and the money of a creature go to those of the party that it joins. What it wears stays its own
/// (K1 0x005641e0, K2 0x005f8960). Somebody who couldn't wear the armor of his template puts on plain clothes. The player's
/// character has to be in the party already.
pub fn join_party(world: &mut World, content: &Content, who: ObjectId) {
    let goods = world.objects.get_mut(who).and_then(Object::creature_mut).map(|creature| &mut creature.goods);
    let Some(goods) = goods else { return };
    let (purse, items) = (std::mem::take(&mut goods.purse), std::mem::take(&mut goods.carried));
    for coin in [Coin::Credits, Coin::Components, Coin::Chemicals] {
        world.supplies.purse.add(coin, purse.get(coin));
    }
    let player = world.party.player;
    for id in items.items() {
        inventory::set_holder(world, *id, player, false, None);
        inventory::stow(world, content, player, *id, Stow { stacks: true, tells: false, is_new: true });
    }
    put_on_clothes(world, content, who);
}

/// K1 0x00501c40. It takes clothes that the party has, or new ones.
fn put_on_clothes(world: &mut World, content: &Content, who: ObjectId) {
    const CLOTHES: &str = "g_a_clothes01";
    let goods = world.objects.get_mut(who).and_then(Object::creature_mut).map(|creature| &mut creature.goods);
    if !goods.is_some_and(|goods| std::mem::take(&mut goods.needs_clothes)) {
        return;
    }
    let player = world.party.player;
    let has_tag =
        |id: &&ObjectId| world.objects.get(**id).is_some_and(|item| item.tag().as_bytes() == CLOTHES.as_bytes());
    let clothes = world.supplies.items.items().iter().find(has_tag).copied().or_else(|| {
        let id = inventory::make(world, content, &Source::Template(ResRef::new(CLOTHES)?))?;
        inventory::item_mut(world, id)?.droppable = true;
        inventory::set_holder(world, id, who, false, None);
        Some(id)
    });
    if let Some(clothes) = clothes {
        inventory::take_out(world, player, clothes);
        wear::dress(world, content, who, clothes, Slot::Body);
    }
}

/// The things of the party belong to another character from now on. Nobody hears of it (K1 0x005667c0).
pub(crate) fn hand_supplies_to(world: &mut World, player: ObjectId) {
    for id in world.supplies.items.items().to_vec() {
        inventory::set_holder(world, id, player, false, None);
    }
}

/// The purse of a creature. Members of the party have one together (K1 0x004edd60).
pub fn purse(world: &World, creature: ObjectId) -> Option<&Purse> {
    let goods = &world.objects.get(creature)?.creature()?.goods;
    Some(if world.party.contains(creature) { &world.supplies.purse } else { &goods.purse })
}

/// The purse of a creature, to change it.
pub fn purse_mut(world: &mut World, creature: ObjectId) -> Option<&mut Purse> {
    let goods = &mut world.objects.get_mut(creature)?.creature_mut()?.goods;
    Some(if world.party.contains(creature) { &mut world.supplies.purse } else { &mut goods.purse })
}

/// What an item is worth before a shop changes it (K1 0x00554000). The number of items in it doesn't count.
pub fn cost(world: &World, item: &Object) -> i32 {
    let Some(part) = item.item() else { return 0 };
    let factor = world.supplies.price_factors.get(&part.base).copied().unwrap_or(1.0);
    item_price(part.cost, factor, item.plot) as i32
}

/// What an item is called, for the player to read.
fn name(world: &World, content: &Content, id: ObjectId) -> ke_frame::Words {
    world.objects.get(id).map(|item| content.phrase(&item.name, Gender::Male)).unwrap_or_default()
}

/// The kind of an item.
fn base<'a>(content: &'a Content, item: &Item) -> Option<&'a BaseItem> {
    content.rules()?.base_item(item.base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn property(name: u16, cost_value: u16) -> Property {
        let what = RawProperty { name, cost_value, ..RawProperty::default() };
        Property { what, parameter_table: 0, upgrade: None, part: None, ready: true, left_today: None, used: None }
    }

    #[test]
    fn a_purse_has_a_bottom_and_a_top() {
        let mut purse = Purse::default();
        purse.add(Coin::Credits, 500);
        purse.take(Coin::Credits, 200);
        purse.take(Coin::Components, 5);
        assert_eq!((purse.credits, purse.components), (300, 0));
        purse.add(Coin::Credits, 999_999_990);
        assert_eq!(purse.credits, Purse::MOST);
    }

    #[test]
    fn an_upgrade_brings_its_property_to_life() {
        let hidden = Property { upgrade: Some(3), ..property(28, 0) };
        let mut item = Item { properties: vec![property(1, 2), hidden], ..Item::default() };
        assert_eq!(item.active().count(), 1);
        item.upgrades = 1 << 3;
        assert_eq!(item.active().count(), 2);
    }
}
