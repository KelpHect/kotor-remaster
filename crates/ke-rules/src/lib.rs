//! The d20 rules of both games: classes, feats, skills, powers, items and combat numbers, read from the 2DA tables.
//!
//! K1 and K2 have separate profiles. Nothing here knows about the world or draws anything: the functions take plain data
//! and, where chance decides, a stream of random numbers.

#![forbid(unsafe_code)]

mod ability;
mod alignment;
mod base_item;
mod bonus;
mod class;
mod damage_type;
mod dice;
mod effect;
mod feat;
mod ids;
mod power;
mod rules;
mod skill;
mod table;
#[cfg(test)]
mod testing;

pub use ability::{Abilities, Ability, modifier};
pub use alignment::{Alignment, AlignmentGroup};
pub use base_item::{BaseItem, Wearer, Wield};
pub use bonus::{
    DefenceBonus, ability_bonus, attack_bonus, damage_immunity, force_resistance, save_bonus, skill_bonus,
};
pub use class::{Class, ClassFeat, ClassSkill, FeatGain, FeatOffer, Rank};
pub use damage_type::DamageTypes;
pub use dice::Dice;
pub use effect::{
    Change, Danger, DefencePart, Effect, EffectKind, Immunity, ItemKey, Opponent, Race, Save, Source, Strike, Versus,
    WeaponPlace, is_immune,
};
pub use feat::Feat;
pub use ids::{BaseItemId, ClassId, FeatId, PowerId};
pub use power::{ForceCosts, Power, PowerKind, Side};
pub use rules::Rules;
pub use skill::{Skill, SkillRule};
pub use table::TableError;
