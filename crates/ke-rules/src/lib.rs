//! The d20 rules of both games: classes, feats, skills, powers, items and combat numbers, read from the 2DA tables.
//!
//! K1 and K2 have separate profiles. Nothing here knows about the world or draws anything: the functions take plain data
//! and, where chance decides, a stream of random numbers.

#![forbid(unsafe_code)]

mod ability;
mod aid;
mod alignment;
mod base_item;
mod body;
mod bonus;
mod casting;
mod chain;
mod class;
mod combat;
mod companion;
mod crafting;
mod creation;
mod creature;
mod damage;
mod damage_bonus;
mod damage_type;
mod dice;
mod effect;
mod encounter;
mod experience;
mod feat;
mod form;
mod ids;
mod item;
mod level_up;
mod lock;
mod mastery;
mod on_hit;
mod power;
mod profile;
mod property;
mod recovery;
mod rules;
mod scaling;
mod sheet;
mod shield;
mod skill;
mod slot;
mod special_strike;
mod speed;
mod stealth;
mod table;
mod talent;
mod template;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod trap;
mod upgrade;

pub use ability::{Abilities, Ability, modifier};
pub use aid::PartyAid;
pub use alignment::{Alignment, AlignmentGroup};
pub use base_item::{BaseItem, SwitchSounds, Wearer, Wield};
pub use body::{Bodies, Body, Drive, Speed, SpeedFactor};
pub use bonus::{DefenceBonus, damage_immunity, force_resistance};
pub use casting::{FlightPath, Gesture, Projectile};
pub use chain::Purpose;
pub use class::{Class, ClassFeat, ClassSkill, FeatGain, FeatOffer, Rank};
pub use combat::{
    Attack, AttackResult, AttackRoll, Certainty, CombatMove, DamageRoll, Deflection, DeflectionRoll, Hand, Hit,
    SaveResult, SaveRoll, SneakView, Touch,
};
pub use companion::Companion;
pub use crafting::{Recipe, Station};
pub use creation::AbilityPurchase;
pub use creature::{AttackBonus, Creature, Defence, Sight};
pub use damage::{Damage, Protection, Wear, Weighting, take_damage};
pub use damage_bonus::DamageBonus;
pub use damage_type::DamageTypes;
pub use dice::Dice;
pub use effect::{
    Change, Danger, DefencePart, Effect, EffectKind, Immunity, ItemKey, Opponent, Pool, Save, Source, Strike, Versus,
    WeaponPlace, is_immune,
};
pub use encounter::{Candidate, Crowd, EncounterRules, choose_any};
pub use experience::{Joining, mentored_experience};
pub use feat::Feat;
pub use form::Form;
pub use ids::{BaseItemId, ClassId, FeatId, PowerId, Race};
pub use item::{Equipment, Grip, Item, ItemProperty, Person, WearError, item_price};
pub use level_up::LevelUp;
pub use lock::LockGrade;
pub use on_hit::OnHitRoll;
pub use power::{Excluded, Power, PowerKind, Price, Side};
pub use property::{OnHit, OnHitKind, Property, RawProperty, Uses};
pub use recovery::Respite;
pub use rules::Rules;
pub use scaling::Scaling;
pub use sheet::{ClassLevels, Growth, LevelDice, SaveBonuses, Sheet, SkillRanks};
pub use skill::{Skill, SkillRule};
pub use slot::Slot;
pub use special_strike::{SpecialStrike, SpecialStrikeKind};
pub use stealth::{Hiding, SenseRolls, Watching, muffled_by_wall};
pub use table::TableError;
pub use talent::Talent;
pub use template::SheetError;
pub use trap::{Pace, TrapKind, TrapRules, TrapTry, TrapWork};
pub use upgrade::{Bench, ColorCrystal, Fitting, Part};
