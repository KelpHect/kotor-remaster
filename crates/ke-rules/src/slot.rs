use crate::WeaponPlace;

/// The places where a creature wears items. The numbers are the bits that templates and tables use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Head = 0,
    Body = 1,
    Hands = 3,
    RightWeapon = 4,
    LeftWeapon = 5,
    LeftArm = 7,
    RightArm = 8,
    Implant = 9,
    Belt = 10,
    CreatureLeft = 14,
    CreatureRight = 15,
    CreatureBite = 16,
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

    /// The place whose bit is `mask`.
    pub fn from_mask(mask: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.mask() == mask)
    }

    /// The bit that stands for the place.
    pub const fn mask(self) -> u32 {
        1 << self as u32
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
