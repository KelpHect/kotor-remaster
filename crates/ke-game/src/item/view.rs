//! What the screens show of items.

use ke_formats::gff::Gender;
use ke_formats::{Game, ResRef};
use ke_frame::{
    ActionView, ChoiceView, ContainerView, Fit, GoodsView, HandView, Hindrance, ItemView, ObjectId, PlaceView,
    PlayerAction, PropertyView, StoreView, VisitView, Words, WorkbenchView,
};
use ke_rules::{Creature, Equipment, Hand, Race, Slot, Station, Wearer, Wield};

use super::inventory::{carried, item};
use super::screen::Screen;
use super::usage::Use;
use super::{Item, Property, base, bench, craft, store, swoop, task, usage, wear};
use crate::content::Content;
use crate::messages::{self, words};
use crate::object::{Object, by_rules, by_rules_wearing};
use crate::world::World;

/// The places on the page for equipment. The last two, for the second pair of weapons, are only in K2.
const PLACES: [Slot; 11] = [
    Slot::Head,
    Slot::Body,
    Slot::Hands,
    Slot::RightWeapon,
    Slot::LeftWeapon,
    Slot::LeftArm,
    Slot::RightArm,
    Slot::Implant,
    Slot::Belt,
    Slot::RightWeapon2,
    Slot::LeftWeapon2,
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
    let is_usable = usage::is_usable(world, content, leader, id, Use::Any);
    let refusal = usage::refusal(world, content, leader, id, is_usable);
    Some(ItemView { object: id, is_usable, refusal, ..look(content, world.objects.get(id)?)? })
}

/// What is to be said about an item without somebody who has it, such as one that could be made. It has no number.
pub(super) fn look(content: &Content, object: &Object) -> Option<ItemView> {
    let part = object.item()?;
    let base = base(content, part)?;
    let words = if part.identified { &part.words.identified } else { &part.words.unidentified };
    Some(ItemView {
        object: ObjectId::INVALID,
        name: content.phrase(&object.name, Gender::Male),
        description: content.phrase(words, Gender::Male),
        icon: icon(content, part).map(|icon| icon.to_string()).unwrap_or_default(),
        base: part.base.0,
        count: part.count.max(0) as u32,
        charges: part.charges,
        uses: part
            .active()
            .filter(|property| property.what.name == Property::POWER)
            .map(|it| usage::uses(part, it))
            .collect(),
        properties: part.active().map(property).collect(),
        is_new: part.is_new,
        is_plot: object.plot,
        is_wearable: base.slots != 0,
        is_usable: false,
        refusal: None,
    })
}

/// The picture of an item. Clothes are told apart by their textures (K1 0x005556b0).
pub(crate) fn icon(content: &Content, item: &Item) -> Option<ResRef> {
    let base = base(content, item)?;
    base.icon(if base.is_body { item.texture } else { item.model })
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

/// What the leader can use without a target, for one of the slots of the display. What he wears on his arms and his belt
/// comes first (K1 0x006197d0, 0x006193a0).
pub(crate) fn uses(world: &World, content: &Content, for_: Use) -> Vec<ActionView> {
    /// The word that says that something is for oneself.
    const SELF: u32 = 38005;
    let leader = world.party.leader();
    let Some(creature) = world.objects.get(leader).and_then(Object::creature) else { return Vec::new() };
    let places = [Slot::LeftArm, Slot::RightArm, Slot::Belt].into_iter().filter(|_| !world.area.restricted);
    let worn = places.filter_map(|slot| creature.goods.worn.get(slot));
    let entry = |id: ObjectId| {
        if !usage::is_usable(world, content, leader, id, for_) {
            return None;
        }
        let item = item(world, id)?;
        let is_ready = item.properties.iter().find(|it| it.what.name == Property::POWER).is_none_or(|it| it.ready);
        // In K2 it may be for somebody else.
        let is_for_leader = content.game() == Game::K1 || for_ != Use::Medicine;
        let hindrance = if is_for_leader && usage::refusal(world, content, leader, id, true).is_some() {
            Some(Hindrance::FullHealth)
        } else {
            (!is_ready).then_some(Hindrance::Unnamed)
        };
        let view = action(world, content, id)?;
        let name =
            format!("{} ({})", messages::name(world, content, world.objects.get(id)?), words(world, content, SELF));
        Some(ActionView { name: Words::Own(name), hindrance, ..view })
    };
    worn.chain(world.supplies.items.items().iter().copied()).filter_map(entry).collect()
}

/// The grenades that the leader can throw (K1 0x006198e0, 0x006196a0).
pub fn grenades(world: &World, content: &Content) -> Vec<ActionView> {
    const GRENADE: u8 = 6;
    let is_grenade =
        |id: &ObjectId| item(world, *id).and_then(|it| base(content, it)).is_some_and(|it| it.item_type == GRENADE);
    let items = world.supplies.items.items().iter().copied().filter(|_| !world.area.restricted);
    items.filter(is_grenade).filter_map(|id| action(world, content, id)).collect()
}

/// The entry for an item in the slots of the display.
pub fn action(world: &World, content: &Content, id: ObjectId) -> Option<ActionView> {
    let (object, item) = (world.objects.get(id)?, item(world, id)?);
    Some(ActionView {
        action: PlayerAction::Item(id),
        name: content.phrase(&object.name, Gender::Male),
        icon: icon(content, item).unwrap_or_default(),
        count: item.count.max(0) as u32,
        hindrance: None,
    })
}

/// What somebody wears, by the places of the page for equipment, and what else could go there (K1 0x006b9470, 0x006b8eb0).
pub(crate) fn places(world: &World, content: &Content, who: ObjectId) -> Vec<PlaceView> {
    let count = if content.game() == Game::K1 { 9 } else { PLACES.len() };
    PLACES.iter().take(count).filter_map(|slot| place(world, content, who, *slot)).collect()
}

fn place(world: &World, content: &Content, who: ObjectId, slot: Slot) -> Option<PlaceView> {
    let creature = world.objects.get(who)?.creature()?;
    let worn = |slot| creature.goods.worn.get(slot);
    let kind = |id: ObjectId| base(content, item(world, id)?);
    // Only the weapon in the right hand can take the left one.
    let hands = slot.weapon_set();
    let right = hands.filter(|(_, left)| *left == slot).and_then(|(right, _)| worn(right)).and_then(kind);
    let is_blocked = right.is_some_and(|right| right.size == 4);
    let race = creature.sheet.race;
    // Whoever can't change a weapon can't change that of the other pair either (K2 0x008ab3f0).
    let first = match slot {
        Slot::RightWeapon2 => Slot::RightWeapon,
        Slot::LeftWeapon2 => Slot::LeftWeapon,
        slot => slot,
    };
    let locked = content.looks().creature(creature.appearance).map_or(0, |look| look.locked_places);
    let choice = |id: &ObjectId| {
        let base = kind(*id)?;
        let is_for_him = match base.wearer {
            Wearer::Anyone => true,
            Wearer::Humans => race == Race::HUMAN,
            Wearer::Droids => race == Race::DROID,
        };
        if !base.goes_into(slot) || !is_for_him {
            return None;
        }
        let pair = match hands {
            Some((_, left)) if left == slot => (right, Some(base)),
            Some((_, left)) if base.size != 4 => (Some(base), worn(left).and_then(kind)),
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
        is_locked: [slot, first].iter().any(|slot| locked & 1 << *slot as u8 != 0),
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
            let row = world.objects.get(object)?.placeable().and_then(|it| usize::try_from(it.appearance).ok());
            let is_searched = row.zip(content.table("placeables")).is_some_and(|(row, table)| {
                content.game() == Game::K2 && table.int(row, table.column("usesearch")).unwrap_or(0) != 0
            });
            Some(VisitView::Container(ContainerView { object, is_searched, items }))
        }
        Screen::Store(object) => {
            let shop = world.objects.get(object)?.store()?;
            let goods = shop.goods.items().iter().filter_map(|id| {
                let is_endless = item(world, *id)?.endless;
                Some(GoodsView { item: look(id)?, price: store::price(world, object, *id), is_endless })
            });
            let offers = world.supplies.items.items().iter().map(|id| store::offer(world, object, *id));
            let worn = store::worn(world, content).into_iter().filter_map(|id| {
                Some(GoodsView { item: look(&id)?, price: store::offer(world, object, id), is_endless: false })
            });
            Some(VisitView::Store(StoreView {
                object,
                sells: shop.sells,
                buys: shop.buys,
                goods: goods.collect(),
                offers: offers.collect(),
                worn: worn.collect(),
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
        Screen::SwoopWorkshop => Some(VisitView::SwoopWorkshop(swoop::view(world, content))),
    }
}

/// Whether the leader lacks hit points, or somebody of the party.
pub(super) fn is_hurt(world: &World, content: &Content, who: ObjectId) -> bool {
    let most = by_rules(world, content, who, |it| it.max_hit_points());
    world.objects.get(who).is_some_and(|object| object.hit_points < most.unwrap_or(object.max_hit_points))
}
