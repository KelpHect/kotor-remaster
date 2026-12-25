//! The d20 rules of both games: classes, feats, skills, powers, items and combat numbers, read from the 2DA tables.
//!
//! K1 and K2 have separate profiles. Nothing here knows about the world or draws anything: the functions take plain data
//! and, where chance decides, a stream of random numbers.

#![forbid(unsafe_code)]

mod ability;
mod alignment;
mod bonus;
mod damage_type;
mod dice;
mod effect;

pub use ability::{Abilities, Ability, modifier};
pub use alignment::{Alignment, AlignmentGroup};
pub use bonus::{
    DefenceBonus, ability_bonus, attack_bonus, damage_immunity, force_resistance, save_bonus, skill_bonus,
};
pub use damage_type::DamageTypes;
pub use dice::Dice;
pub use effect::{
    Change, Danger, DefencePart, Effect, EffectKind, Immunity, ItemKey, Opponent, Race, Save, Skill, Source, Strike,
    Versus, WeaponPlace, is_immune,
};
