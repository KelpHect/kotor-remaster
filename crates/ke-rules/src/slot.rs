use ke_reflect::Reflect;

use crate::WeaponPlace;

/// The places where a creature wears items. The numbers are the bits that templates and tables use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum Slot {
    /// Helmets, masks and the sensors of droids.
    Head = 0,
    /// Armor, robes, clothes and platings.
    Body = 1,
    /// Gloves, and the first tool of a droid.
    Hands = 3,
    /// The weapon in the right hand, or in both.
    RightWeapon = 4,
    /// The weapon in the left hand.
    LeftWeapon = 5,
    /// The left forearm.
    LeftArm = 7,
    /// The right forearm.
    RightArm = 8,
    /// An implant, or the second tool of a droid.
    Implant = 9,
    /// The belt, or the shield of a droid.
    Belt = 10,
    /// The left claw of a creature.
    CreatureLeft = 14,
    /// The right claw of a creature.
    CreatureRight = 15,
    /// The bite of a creature.
    CreatureBite = 16,
    /// The hide of a creature.
    CreatureHide = 17,
    /// The right hand of the second set of weapons, which only K2 has.
    RightWeapon2 = 18,
    /// The left hand of the second set of weapons, which only K2 has.
    LeftWeapon2 = 19,
}

impl Slot {
    /// All of them, by number.
    pub const ALL: [Self; 15] = [
        Self::Head,
        Self::Body,
        Self::Hands,
        Self::RightWeapon,
        Self::LeftWeapon,
        Self::LeftArm,
        Self::RightArm,
        Self::Implant,
        Self::Belt,
        Self::CreatureLeft,
        Self::CreatureRight,
        Self::CreatureBite,
        Self::CreatureHide,
        Self::RightWeapon2,
        Self::LeftWeapon2,
    ];

    /// The place with this number, which scripts use.
    pub fn from_number(number: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| *slot as i32 == number)
    }

    /// The place whose bit is `mask`.
    pub fn from_mask(mask: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.mask() == mask)
    }

    /// The bit that stands for the place.
    pub const fn mask(self) -> u32 {
        1 << self as u32
    }

    /// The right and the left hand of the set of weapons to which this hand belongs.
    pub const fn weapon_set(self) -> Option<(Self, Self)> {
        match self {
            Self::RightWeapon | Self::LeftWeapon => Some((Self::RightWeapon, Self::LeftWeapon)),
            Self::RightWeapon2 | Self::LeftWeapon2 => Some((Self::RightWeapon2, Self::LeftWeapon2)),
            _ => None,
        }
    }

    /// The weapon that an item worn here counts for. An effect of any other item counts for all weapons. K1 0x004e5e80.
    pub fn weapon_place(self) -> Option<WeaponPlace> {
        match self {
            Self::Hands => Some(WeaponPlace::Hands),
            Self::RightWeapon => Some(WeaponPlace::MainHand),
            Self::LeftWeapon => Some(WeaponPlace::OffHand),
            Self::CreatureLeft => Some(WeaponPlace::CreatureLeft),
            Self::CreatureRight => Some(WeaponPlace::CreatureRight),
            Self::CreatureBite => Some(WeaponPlace::CreatureBite),
            _ => None,
        }
    }
}
