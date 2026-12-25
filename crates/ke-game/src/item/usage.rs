//! Using items: which ones somebody can use, and what is used up.

use ke_frame::ObjectId;
use ke_rules::Skill;

use super::inventory::item;
use super::{Property, base, view, wear};
use crate::content::Content;
use crate::object::by_rules;
use crate::world::World;

/// What an item is for, as the slots of the display sort it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// Medicine, and repair for droids.
    Medicine,
    /// Mines, which somebody lays.
    Mine,
    /// Everything else that needs no target.
    Other,
    /// Any of these.
    Any,
}

impl Use {
    fn includes(self, other: Self) -> bool {
        self == Self::Any || self == other
    }
}

/// The kinds of items by the column `itemtype` of `baseitems.2da`, as far as using them goes.
mod kind {
    /// Bracers with a power, and shields. They work when they are worn.
    pub const WORN: [u8; 3] = [12, 13, 20];
    pub const STIMULANT: u8 = 25;
    pub const REPAIR_KIT: u8 = 26;
    pub const MINE: u8 = 28;
    pub const MEDPAC: u8 = 45;
    /// Medicine for the whole party.
    pub const SQUAD_MEDPAC: u8 = 47;
}

/// `itempropdef.2da`: a mine that can be laid.
const TRAP: u16 = 46;

/// Texts that say why an item can't be used.
mod refusal {
    /// It is worn.
    pub const WEARABLE: u32 = 42485;
    /// It is no use here.
    pub const USELESS: u32 = 42486;
    pub const FULL_HEALTH: u32 = 42499;
    pub const SQUAD_FULL_HEALTH: u32 = 48494;
}

/// Whether somebody can use an item that needs no target (K1 0x00616520).
pub(crate) fn is_usable(world: &World, content: &Content, who: ObjectId, id: ObjectId, for_: Use) -> bool {
    let Some(object) = world.objects.get(id) else { return false };
    let Some(part) = object.item() else { return false };
    let Some(kind) = base(content, part).map(|base| base.item_type) else { return false };
    let has = |property: u16| part.active().find(|other| other.what.name == property);
    let can_use = || {
        let rules = content.rules()?;
        by_rules(world, content, who, |it| it.can_use(&part.rule(id, rules)))
    };
    let knows_mines = || by_rules(world, content, who, |it| it.can_use_skill(Skill::Demolitions));
    let power = has(Property::POWER);
    // What the story needs works also where nothing else does, and whether it is ready doesn't matter.
    let is_ready = |property: Option<&Property>| object.plot || property.is_none_or(|property| property.ready);
    if world.area.restricted && !object.plot {
        return false;
    }
    let is_remedy = match kind {
        kind::MEDPAC | kind::SQUAD_MEDPAC | kind::REPAIR_KIT => for_.includes(Use::Medicine),
        kind::STIMULANT => for_.includes(Use::Other),
        _ => false,
    };
    let fits = if is_remedy && !object.plot {
        is_ready(power)
    } else if kind == kind::MINE && for_.includes(Use::Mine) {
        let trap = has(TRAP);
        trap.is_none_or(|trap| trap.ready && knows_mines() == Some(true))
    } else {
        let is_in_place = !kind::WORN.contains(&kind) || wear::is_worn(world, who, id);
        let is_for_oneself = power.and_then(|power| {
            let powers = content.table("spells")?;
            powers.int(power.what.subtype.into(), powers.column("itemtargeting"))
        });
        for_.includes(Use::Other) && is_in_place && power.is_some() && is_ready(power) && is_for_oneself == Some(1)
    };
    fits && can_use() == Some(true)
}

/// Why the player can't use an item on the page for the inventory, as the number of a text (K1 0x006b44d0).
pub(super) fn refusal(world: &World, content: &Content, who: ObjectId, id: ObjectId, is_usable: bool) -> Option<u32> {
    let base = base(content, item(world, id)?)?;
    let is_hurt = |who: ObjectId| view::is_hurt(world, content, who);
    match base.item_type {
        _ if !is_usable && base.slots != 0 => Some(refusal::WEARABLE),
        _ if !is_usable => Some(refusal::USELESS),
        kind::MEDPAC | kind::REPAIR_KIT if !is_hurt(who) => Some(refusal::FULL_HEALTH),
        kind::SQUAD_MEDPAC if !world.party.members().iter().any(|member| is_hurt(*member)) => {
            Some(refusal::SQUAD_FULL_HEALTH)
        }
        _ => None,
    }
}
