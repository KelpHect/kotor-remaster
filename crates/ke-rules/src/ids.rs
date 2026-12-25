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

    // From here on only K2 has them. A name with a 1 is the first of a row of feats that build on each other.

    pub const EVASION: Self = Self(125);
    /// The first of ten.
    pub const TARGETING_1: Self = Self(126);
    pub const CLOSE_COMBAT: Self = Self(139);
    pub const IMPROVED_CLOSE_COMBAT: Self = Self(140);
    pub const REGENERATE_FORCE_POINTS: Self = Self(143);
    pub const DARK_SIDE_CORRUPTION: Self = Self(149);
    pub const IGNORE_PAIN_1: Self = Self(150);
    pub const INCREASE_COMBAT_DAMAGE_1: Self = Self(153);
    pub const SUPERIOR_FOCUS_LIGHTSABER_1: Self = Self(156);
    pub const SUPERIOR_FOCUS_TWO_WEAPONS_1: Self = Self(159);
    pub const LIGHT_SIDE_ENLIGHTENMENT: Self = Self(167);
    pub const DEFLECT: Self = Self(168);
    pub const INNER_STRENGTH_1: Self = Self(169);
    pub const INCREASE_MELEE_DAMAGE_1: Self = Self(172);
    /// The first of seven, one for each skill but persuasion, in an order of their own.
    pub const CLASS_SKILL_AWARENESS: Self = Self(183);
    pub const DUAL_STRIKE_1: Self = Self(190);
    pub const FINESSE_LIGHTSABERS: Self = Self(193);
    pub const FINESSE_MELEE_WEAPONS: Self = Self(194);
    pub const MOBILITY: Self = Self(195);
    pub const REGENERATE_HIT_POINTS: Self = Self(196);
    /// Without it somebody who hides walks. K2 0x00575df0.
    pub const STEALTH_RUN: Self = Self(197);
    pub const SURVIVAL: Self = Self(199);
    pub const PERSONAL_CLOAKING_SHIELD: Self = Self(201);
    pub const MENTOR: Self = Self(202);
    pub const WAR_VETERAN: Self = Self(206);
    pub const COMPLEX_UNARMED_ANIMATIONS: Self = Self(207);
    pub const ECHANI_STRIKE_1: Self = Self(209);
    /// The first of eight.
    pub const UNARMED_SPECIALIST_1: Self = Self(212);
    pub const SHIELD_BREAKER: Self = Self(220);
    pub const REPULSOR_STRIKE_1: Self = Self(221);
    pub const WOOKIEE_TOUGHNESS_2: Self = Self(224);
    pub const WOOKIEE_TOUGHNESS_3: Self = Self(225);
    pub const ASSASSIN_PROTOCOL_1: Self = Self(228);
    pub const MINE_IMMUNITY: Self = Self(238);
    /// The first of five.
    pub const PRECISE_SHOT_1: Self = Self(240);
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

impl PowerId {
    pub const AFFECT_MIND: Self = Self(6);
    pub const DOMINATE_MIND: Self = Self(14);
    // K2 only.
    pub const CRUSH_OPPOSITION_1: Self = Self(144);
    pub const CRUSH_OPPOSITION_3: Self = Self(146);
    pub const CRUSH_OPPOSITION_6: Self = Self(149);
    pub const FORCE_CAMOUFLAGE: Self = Self(156);
    pub const IMPROVED_FORCE_CAMOUFLAGE: Self = Self(157);
    pub const MASTER_FORCE_CAMOUFLAGE: Self = Self(158);
    pub const FORCE_SCREAM: Self = Self(159);
    pub const MASTER_FORCE_SCREAM: Self = Self(161);
    pub const FORCE_REPULSION: Self = Self(162);
    pub const FORCE_REDIRECTION: Self = Self(163);
    pub const FURY: Self = Self(164);
    pub const INSPIRE_FOLLOWERS_1: Self = Self(167);
    pub const INSPIRE_FOLLOWERS_3: Self = Self(169);
    pub const INSPIRE_FOLLOWERS_6: Self = Self(172);
    pub const BATTLE_PRECOGNITION: Self = Self(179);
}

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
    // K2 only.
    pub const WEAPON_MASTER: Self = Self(11);
    pub const JEDI_MASTER: Self = Self(12);
    pub const WATCHMAN: Self = Self(13);
    pub const MARAUDER: Self = Self(14);
    pub const SITH_LORD: Self = Self(15);
    pub const ASSASSIN: Self = Self(16);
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
