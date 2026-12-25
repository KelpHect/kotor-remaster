//! What the screens show of items.

use ke_formats::gff::Gender;
use ke_frame::{
    ChoiceView, ContainerView, Fit, GoodsView, HandView, ItemView, ObjectId, PlaceView, PropertyView, StoreView,
    VisitView, WorkbenchView,
};
use ke_rules::{Creature, Equipment, Hand, Race, Slot, Station, Wearer, Wield};

use super::inventory::{carried, item};
use super::screen::Screen;
use super::{Item, Property, base, bench, craft, store, task, usage, wear};
use crate::content::Content;
use crate::object::{Object, by_rules, by_rules_wearing};
use crate::world::World;

/// The places on the page for equipment.
const PLACES: [Slot; 9] = [
    Slot::Head,
    Slot::Body,
    Slot::Hands,
    Slot::RightWeapon,
    Slot::LeftWeapon,
    Slot::LeftArm,
    Slot::RightArm,
    Slot::Implant,
    Slot::Belt,
];

/// Texts that say why something can't be done.
mod refusal {
    /// The story doesn't let the player change anything here.
    pub const RESTRICTED: u32 = 42346;
    /// The weapon in the other hand needs this one, too.
    pub const NO_FREE_HAND: u32 = 42344;
    /// There is nothing that fits.
    pub const NOTHING_FITS: u32 = 42345;
}

/// What the party carries.
pub(crate) fn pack(world: &World, content: &Content) -> Vec<ItemView> {
    let items = world.supplies.items.items();
    items.iter().filter_map(|id| view(world, content, *id)).collect()
}

/// An item. What it says about its use is meant for the leader.
pub(crate) fn view(world: &World, content: &Content, id: ObjectId) -> Option<ItemView> {
    let leader = world.party.leader();
    let is_usable = usage::is_usable(world, content, leader, id, usage::Use::Any);
    let refusal = usage::refusal(world, content, leader, id, is_usable);
    Some(ItemView { object: id, is_usable, refusal, ..look(content, world.objects.get(id)?)? })
}

/// What is to be said about an item without somebody who has it, such as one that could be made. It has no number.
pub(super) fn look(content: &Content, object: &Object) -> Option<ItemView> {
    let part = object.item()?;
    let base = base(content, part)?;
    let words = if part.identified { &part.words.identified } else { &part.words.unidentified };
    // Clothes are told apart by their textures (K1 0x005556b0).
    let icon = base.icon(if base.is_body { part.texture } else { part.model });
    Some(ItemView {
        object: ObjectId::INVALID,
        name: content.phrase(&object.name, Gender::Male),
        description: content.phrase(words, Gender::Male),
        icon: icon.map(|icon| icon.to_string()).unwrap_or_default(),
        base: part.base.0,
        count: part.count.max(0) as u32,
        charges: part.charges,
        uses: part.active().filter(|property| property.what.name == Property::POWER).map(|it| uses(part, it)).collect(),
        properties: part.active().map(property).collect(),
        is_new: part.is_new,
        is_plot: object.plot,
        is_wearable: base.slots != 0,
        is_usable: false,
        refusal: None,
    })
}

/// How often a power of an item can be used now, and at most. 0 at most means that it never runs out (K1 0x00555a60,
/// 0x0055a510).
fn uses(item: &Item, property: &Property) -> [u16; 2] {
    let (now, full) = (u16::from(item.charges), u16::from(item.max_charges));
    let [left, most] = match property.what.cost_value {
        // These take 5, 4 and 3 charges each time.
        cost @ 2..=4 => [now / (7 - cost), full / (7 - cost)],
        // This takes 2, but the original says how often it could be used if it took 1.
        5 => [now / 2, full],
        6 => [now, full],
        cost @ 8..=12 => [property.left_today.unwrap_or(0).into(), cost - 7],
        14..=18 => [1, 1],
        _ => [0, 0],
    };
    [if property.ready { left } else { 0 }, most]
}

/// Something that an item does, for the screen to put into words.
pub(super) fn property(property: &Property) -> PropertyView {
    PropertyView {
        property: property.what.name,
        subtype: property.what.subtype,
        cost_table: property.what.cost_table,
        cost: property.what.cost_value,
        parameter_table: property.parameter_table,
        parameter: property.what.param1_value,
    }
}

/// What somebody wears, by the places of the page for equipment, and what else could go there (K1 0x006b9470, 0x006b8eb0).
pub(crate) fn places(world: &World, content: &Content, who: ObjectId) -> Vec<PlaceView> {
    PLACES.iter().filter_map(|slot| place(world, content, who, *slot)).collect()
}

fn place(world: &World, content: &Content, who: ObjectId, slot: Slot) -> Option<PlaceView> {
    let creature = world.objects.get(who)?.creature()?;
    let worn = |slot| creature.goods.worn.get(slot);
    let kind = |id: ObjectId| base(content, item(world, id)?);
    // Only the weapon in the right hand can take the left one.
    let right = worn(Slot::RightWeapon).filter(|_| slot == Slot::LeftWeapon).and_then(kind);
    let is_blocked = right.is_some_and(|right| right.size == 4);
    let race = creature.sheet.race;
    let choice = |id: &ObjectId| {
        let base = kind(*id)?;
        let is_for_him = match base.wearer {
            Wearer::Anyone => true,
            Wearer::Humans => race == Race::HUMAN,
            Wearer::Droids => race == Race::DROID,
        };
        if base.slots & slot.mask() == 0 || !is_for_him {
            return None;
        }
        let pair = match slot {
            Slot::RightWeapon if base.size != 4 => (Some(base), worn(Slot::LeftWeapon).and_then(kind)),
            Slot::LeftWeapon => (right, Some(base)),
            _ => (None, None),
        };
        let fit = match pair {
            (Some(right), Some(left)) if !goes_with(right.wield, left.wield) => Fit::Unpaired,
            _ if wear::fit(world, content, who, *id, slot).is_ok() => Fit::Fits,
            _ => Fit::Refused,
        };
        Some(ChoiceView { item: *id, fit })
    };
    let carried = carried(world, who).filter(|_| !is_blocked).map(|items| items.items()).unwrap_or_default();
    let choices: Vec<ChoiceView> = carried.iter().filter_map(choice).collect();
    let refusal = if world.area.restricted {
        Some(refusal::RESTRICTED)
    } else if slot == Slot::Body && task::is_fighting(world, who) {
        Some(task::NO_ARMOR_ON)
    } else if is_blocked {
        Some(refusal::NO_FREE_HAND)
    } else if choices.is_empty() && worn(slot).is_none() {
        Some(refusal::NOTHING_FITS)
    } else {
        None
    };
    Some(PlaceView {
        slot: slot as u8,
        worn: worn(slot).and_then(|id| view(world, content, id)),
        is_taken: right.is_some_and(|right| right.size == 4 || right.wield == Some(Wield::TwoHanded)),
        refusal,
        choices,
    })
}

/// Whether two weapons can be held at once: two of one kind that needs one hand.
fn goes_with(right: Option<Wield>, left: Option<Wield>) -> bool {
    right == left && matches!(right, Some(Wield::OneHanded | Wield::Pistol))
}

/// What the hands of somebody do in a fight, the right one first. The left one only when it does something
/// (K1 0x006b9970).
pub(crate) fn hands(world: &World, content: &Content, who: ObjectId) -> Option<(HandView, Option<HandView>)> {
    let equipment = wear::equipment(world, content.rules()?, who);
    let look = |it: &Creature<'_>, hand: Hand| {
        let strike = it.strike(hand, false);
        let (low, high) = it.damage_range(strike);
        // The same without anything that works on it.
        let bare = Creature { effects: &[], ..*it }.damage_range(strike);
        let attack = it.attack_bonus(strike, None).total();
        HandView {
            damage: [low, high],
            is_damage_raised: low > bare.0 || high > bare.1,
            attack,
            is_attack_raised: attack > it.base_attack(),
        }
    };
    let has_second = equipment.get(Slot::LeftWeapon).is_some() || ends_twice(content, &equipment);
    let both = |it: &Creature<'_>| (look(it, Hand::Main), has_second.then(|| look(it, Hand::Off)));
    by_rules_wearing(world, content, who, &equipment, both)
}

fn ends_twice(content: &Content, equipment: &Equipment) -> bool {
    let right = equipment.get(Slot::RightWeapon).and_then(|item| content.rules()?.base_item(item.base));
    right.is_some_and(|right| right.wield == Some(Wield::TwoHanded))
}

/// The container, the shop, the workbench or the lab that is open.
pub(crate) fn visit(world: &World, content: &Content) -> Option<VisitView> {
    let look = |id: &ObjectId| view(world, content, *id);
    match world.supplies.screen? {
        Screen::Container(object) => {
            let items = carried(world, object)?.items().iter().filter_map(look).collect();
            Some(VisitView::Container(ContainerView { object, items }))
        }
        Screen::Store(object) => {
            let shop = world.objects.get(object)?.store()?;
            let goods = shop.goods.items().iter().filter_map(|id| {
                let is_endless = item(world, *id)?.endless;
                Some(GoodsView { item: look(id)?, price: store::price(world, object, *id), is_endless })
            });
            let offers = world.supplies.items.items().iter().map(|id| store::offer(world, object, *id));
            Some(VisitView::Store(StoreView {
                object,
                sells: shop.sells,
                buys: shop.buys,
                goods: goods.collect(),
                offers: offers.collect(),
            }))
        }
        Screen::Workbench(open) => Some(VisitView::Workbench(WorkbenchView {
            only: open.item,
            only_crafts: !open.upgrades,
            craft: open.craft.and_then(|open| craft::view(world, content, Station::Workbench, &open)),
            items: bench::view(world, content, open.item),
        })),
        Screen::Lab(open) => craft::view(world, content, Station::Lab, &open).map(VisitView::Lab),
        Screen::DataPad(id) => {
            let words = &item(world, id)?.words.identified;
            Some(VisitView::DataPad(content.phrase(words, Gender::Male)))
        }
    }
}

/// Whether the leader lacks hit points, or somebody of the party.
pub(super) fn is_hurt(world: &World, content: &Content, who: ObjectId) -> bool {
    let most = by_rules(world, content, who, |it| it.max_hit_points());
    world.objects.get(who).is_some_and(|object| object.hit_points < most.unwrap_or(object.max_hit_points))
}
