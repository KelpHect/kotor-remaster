//! The rows of the tables that rules name directly. They are the same in both games.

use ke_reflect::Reflect;

/// A feat, by its row in `feat.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct FeatId(pub u16);

impl FeatId {
    pub const ADVANCED_JEDI_DEFENSE: Self = Self(1);
    pub const TWO_WEAPON_FIGHTING: Self = Self(3);
    pub const CAUTION: Self = Self(7);
    pub const CRITICAL_STRIKE: Self = Self(8);
    pub const ADVANCED_TWO_WEAPON_FIGHTING: Self = Self(9);
    pub const EMPATHY: Self = Self(10);
    pub const FLURRY: Self = Self(11);
    pub const GEAR_HEAD: Self = Self(12);
    pub const CONDITIONING: Self = Self(13);
    pub const IMPROVED_POWER_ATTACK: Self = Self(17);
    pub const IMPROVED_POWER_BLAST: Self = Self(18);
    pub const IMPROVED_CRITICAL_STRIKE: Self = Self(19);
    pub const IMPROVED_SNIPER_SHOT: Self = Self(20);
    pub const IMPROVED_CONDITIONING: Self = Self(21);
    pub const MASTER_CONDITIONING: Self = Self(22);
    pub const MASTER_JEDI_DEFENSE: Self = Self(24);
    pub const MASTER_RAPID_SHOT: Self = Self(26);
    pub const POWER_ATTACK: Self = Self(28);
    pub const POWER_BLAST: Self = Self(29);
    pub const RAPID_SHOT: Self = Self(30);
    pub const SNIPER_SHOT: Self = Self(31);
    pub const MASTER_FLURRY: Self = Self(53);
    pub const JEDI_DEFENSE: Self = Self(55);
    /// The first of ten, one for each die of sneak attack damage.
    pub const SNEAK_ATTACK_1: Self = Self(60);
    pub const MASTER_SNIPER_SHOT: Self = Self(77);
    pub const MASTER_CRITICAL_STRIKE: Self = Self(81);
    pub const MASTER_POWER_BLAST: Self = Self(82);
    pub const MASTER_POWER_ATTACK: Self = Self(83);
    pub const TOUGHNESS: Self = Self(84);
    pub const MASTER_TWO_WEAPON_FIGHTING: Self = Self(85);
    pub const FORCE_FOCUS: Self = Self(88);
    pub const ADVANCED_FORCE_FOCUS: Self = Self(89);
    pub const MASTER_FORCE_FOCUS: Self = Self(90);
    pub const IMPROVED_FLURRY: Self = Self(91);
    pub const IMPROVED_RAPID_SHOT: Self = Self(92);
    pub const PROFICIENCY_ALL: Self = Self(93);
    pub const WOOKIEE_TOUGHNESS: Self = Self(95);
    pub const FORCE_JUMP: Self = Self(101);
    pub const ADVANCED_FORCE_JUMP: Self = Self(102);
    pub const MASTER_FORCE_JUMP: Self = Self(103);
    pub const DUELING: Self = Self(113);
    pub const ADVANCED_DUELING: Self = Self(114);
    pub const MASTER_DUELING: Self = Self(115);
    pub const FORCE_SENSITIVE: Self = Self(116);
    pub const IMPROVED_CAUTION: Self = Self(117);
    pub const MASTER_CAUTION: Self = Self(118);
    pub const IMPROVED_GEAR_HEAD: Self = Self(119);
    pub const MASTER_GEAR_HEAD: Self = Self(120);
    pub const IMPROVED_EMPATHY: Self = Self(121);
    pub const MASTER_EMPATHY: Self = Self(122);
    pub const IMPROVED_TOUGHNESS: Self = Self(123);
    pub const MASTER_TOUGHNESS: Self = Self(124);
    /// The feats from here on are in K2 only.
    pub const REGENERATE_FORCE_POINTS: Self = Self(143);
    pub const REGENERATE_HIT_POINTS: Self = Self(196);
}

/// A race, by its row in `racialtypes.2da`. Only droids and humans have rules of their own. K1 also has over a hundred
/// creatures with the number of an empty row, which are neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct Race(pub u8);

impl Race {
    pub const DROID: Self = Self(5);
    pub const HUMAN: Self = Self(6);
}

/// A Force power or another ability with an effect, by its row in `spells.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct PowerId(pub u16);

/// A class, by its row in `classes.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct ClassId(pub u8);

impl ClassId {
    pub const SOLDIER: Self = Self(0);
    pub const SCOUT: Self = Self(1);
    pub const SCOUNDREL: Self = Self(2);
    pub const JEDI_GUARDIAN: Self = Self(3);
    pub const JEDI_CONSULAR: Self = Self(4);
    pub const JEDI_SENTINEL: Self = Self(5);
}

/// A kind of item, by its row in `baseitems.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct BaseItemId(pub u16);

impl BaseItemId {
    /// Whether it is one of the three kinds of lightsaber. K1 0x00555690.
    pub fn is_lightsaber(self) -> bool {
        matches!(self.0, 8..=10)
    }
}
