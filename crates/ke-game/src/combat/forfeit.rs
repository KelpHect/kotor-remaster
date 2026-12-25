//! What a duel of K2 forbids. Whoever of the party does it all the same has lost the duel: the script of the area hears of it.

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{BaseItemId, Slot};

use crate::content::Content;
use crate::event::Signal;
use crate::world::World;

/// What a duel forbids, and what of that was done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "DuelTerms")]
pub struct Terms {
    /// The bits of [`Forbidden`], as `SetForfeitConditions` gives them.
    pub forbidden: i32,
    /// What was done last of that, or 0: `GetLastForfeitViolation`.
    pub broken: i32,
}

/// What a duel can forbid, with the numbers that scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forbidden {
    /// Any power.
    Power = 1,
    /// Any item.
    Item = 2,
    /// Any weapon.
    Weapon = 4,
    /// All weapons except the one for the duels on Dxun.
    OtherWeapon = 8,
    /// Anything worn on the body.
    Armor = 16,
    /// Weapons that shoot.
    RangedWeapon = 32,
    /// Lightsabers.
    Lightsaber = 64,
    /// All items except shields.
    OtherItem = 128,
}

/// Somebody puts on an item: weapons and armor can be forbidden (K2 0x0056d6f0).
pub(crate) fn put_on(world: &mut World, content: &Content, id: ObjectId, item: ObjectId, slot: Slot) {
    /// The tag of the weapon for the duels on Dxun.
    const DUEL_SWORD: &[u8] = b"pl_sword";
    if world.combat.terms.forbidden == 0 {
        return;
    }
    let Some(object) = world.objects.get(item) else { return };
    let base = object.item().map(|item| item.base);
    let is_ranged = base.and_then(|base| content.rules()?.base_item(base)).is_some_and(|base| base.is_ranged);
    let deeds = match slot {
        Slot::Body => vec![(true, Forbidden::Armor)],
        Slot::RightWeapon | Slot::LeftWeapon => vec![
            (true, Forbidden::Weapon),
            (!object.tag().as_bytes().eq_ignore_ascii_case(DUEL_SWORD), Forbidden::OtherWeapon),
            (is_ranged, Forbidden::RangedWeapon),
            (base.is_some_and(BaseItemId::is_lightsaber), Forbidden::Lightsaber),
        ],
        _ => return,
    };
    check(world, id, deeds.into_iter().filter(|(is_so, _)| *is_so).map(|(_, deed)| deed));
}

/// Somebody does something that may be forbidden. The first of these names that is forbidden is the one that counts (K2
/// 0x0056d6f0, 0x0057b4c0, 0x0058b360, 0x0065be70).
pub(crate) fn check(world: &mut World, id: ObjectId, deed: impl IntoIterator<Item = Forbidden>) {
    /// The number of the event for the script of the area.
    const FORFEIT: i32 = 4001;
    let forbidden = world.combat.terms.forbidden;
    let broken = deed.into_iter().map(|deed| deed as i32).find(|deed| forbidden & deed != 0);
    if let Some(broken) = broken.filter(|_| world.party.contains(id)) {
        world.combat.terms.broken = broken;
        world.events.signal(world.clock.now(), id, world.area.object, Signal::UserDefined(FORFEIT));
    }
}
