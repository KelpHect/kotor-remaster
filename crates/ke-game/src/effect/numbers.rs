//! What effects change, in the words of the rules.
//!
//! An effect keeps its numbers in the places that the original has for them, and each kind has places of its own. Only this
//! file knows them (K1 0x004f3fe0, 0x005a6960, 0x005ad0e0).

use ke_rules::{
    Ability, AlignmentGroup, Change, DamageTypes, Danger, DefencePart, EffectKind, Immunity, ItemKey, Pool, Race,
    Rules, Save, Skill, Source, Versus, WeaponPlace,
};
use ke_script::Effect;

use super::{Kind, int};

/// The number that stands for every race: how many there are.
pub(crate) const ALL_RACES: i32 = 7;

/// The number that stands for every skill (K1 0x00533d00).
pub(super) const ALL_SKILLS: i32 = 255;

/// The number that stands for all damage (K1 0x00530b20). Defence against it counts against everything.
pub(crate) const ALL_DAMAGE: i32 = 16391;

/// The number that scripts have for the same (K2 0x00599f00).
const ALL_DAMAGE_OF_SCRIPTS: i32 = 8199;

/// In an effect that gives points back: that they are Force points.
pub(super) const FORCE_POINTS: i32 = 54;

/// What the rules have to know about an effect, if it changes a number or keeps other effects away.
///
/// `is_item` says whether whoever made it is an item. Effects of one item don't add up.
pub(super) fn by_rules(effect: &Effect, rules: &Rules, is_item: bool) -> Option<ke_rules::Effect> {
    let source =
        Source { item: is_item.then(|| ItemKey(effect.creator.raw())), spell: u16::try_from(effect.spell).ok() };
    Some(ke_rules::Effect { kind: change(effect, rules)?, source })
}

fn change(effect: &Effect, rules: &Rules) -> Option<EffectKind> {
    use Change::{Decrease, Increase};
    let kind = Kind::from_number(effect.kind)?;
    let ints = |place| int(effect, place);
    let types = |place| DamageTypes::from_bits(ints(place) as u16);
    let versus = |race, alignment| Versus {
        race: u8::try_from(ints(race)).ok().filter(|race| i32::from(*race) != ALL_RACES).map(Race),
        alignment: AlignmentGroup::from_number(ints(alignment)),
    };
    let ability =
        |change| Some(EffectKind::Ability { change, ability: Ability::from_number(ints(0))?, amount: ints(1) });
    let attack =
        |change| Some(EffectKind::Attack { change, amount: ints(0), weapon: weapon(ints(1))?, versus: versus(2, 4) });
    let damage = |change| {
        Some(EffectKind::Damage {
            change,
            bonus: rules.damage_bonus(ints(0)),
            types: types(1),
            weapon: weapon(ints(5))?,
            versus: versus(2, 4),
        })
    };
    let defence = |change| {
        Some(EffectKind::Defence {
            change,
            part: DefencePart::from_number(ints(0))?,
            amount: ints(1),
            versus: versus(2, 4),
            against: (!matches!(ints(5), ALL_DAMAGE | ALL_DAMAGE_OF_SCRIPTS)).then(|| types(5)),
        })
    };
    let save = |change| EffectKind::Save {
        change,
        save: Save::from_number(ints(1)),
        amount: ints(0),
        against: Danger::from_number(ints(2)),
        versus: versus(3, 5),
    };
    let skill = |change| {
        let skill = if ints(0) == ALL_SKILLS { None } else { Some(Skill::from_number(ints(0))?) };
        Some(EffectKind::Skill { change, skill, amount: ints(1), versus: versus(2, 4) })
    };
    let immunity = |change| EffectKind::DamageImmunity { change, types: types(0), percent: ints(1) };
    let left = |place| Some(ints(place)).filter(|left| *left != 0);
    Some(match kind {
        Kind::AbilityIncrease => ability(Increase)?,
        Kind::AbilityDecrease => ability(Decrease)?,
        Kind::AttackIncrease => attack(Increase)?,
        Kind::AttackDecrease => attack(Decrease)?,
        Kind::DamageIncrease => damage(Increase)?,
        Kind::DamageDecrease => damage(Decrease)?,
        Kind::DefenceIncrease => defence(Increase)?,
        Kind::DefenceDecrease => defence(Decrease)?,
        Kind::SaveIncrease => save(Increase),
        Kind::SaveDecrease => save(Decrease),
        Kind::SkillIncrease => skill(Increase)?,
        Kind::SkillDecrease => skill(Decrease)?,
        Kind::DamageImmunityIncrease => immunity(Increase),
        Kind::DamageImmunityDecrease => immunity(Decrease),
        Kind::DamageReduction => EffectKind::DamageReduction { amount: ints(0), power: ints(1), left: left(2) },
        Kind::DamageResistance => EffectKind::DamageResistance {
            types: types(0),
            amount: ints(1),
            left: left(2),
            weak_to: types(3),
            is_shield: ints(4) != 0,
        },
        Kind::ForceBody => EffectKind::ForceBody { stage: u8::try_from(ints(0)).unwrap_or(u8::MAX) },
        Kind::PureDark if ints(0) != 0 => EffectKind::MaxForcePoints(ints(0)),
        Kind::SpeedIncrease => EffectKind::Speed { change: Increase, percent: ints(0) },
        Kind::SpeedDecrease => EffectKind::Speed { change: Decrease, percent: ints(0) },
        Kind::ForceRecovery => EffectKind::RecoveryRate { pool: Pool::ForcePoints, percent: ints(0) },
        Kind::HitPointRecovery => EffectKind::RecoveryRate { pool: Pool::HitPoints, percent: ints(0) },
        Kind::ForceResistanceIncrease => EffectKind::ForceResistance { change: Increase, amount: ints(0) },
        Kind::ForceResistanceDecrease => EffectKind::ForceResistance { change: Decrease, amount: ints(0) },
        Kind::Regenerate => EffectKind::Regeneration {
            pool: if ints(4) == FORCE_POINTS { Pool::ForcePoints } else { Pool::HitPoints },
            amount: ints(0),
            interval: ints(1) as u32,
        },
        Kind::DeflectionIncrease => EffectKind::BoltDeflection { change: Increase, amount: ints(0) },
        Kind::DeflectionDecrease => EffectKind::BoltDeflection { change: Decrease, amount: ints(0) },
        Kind::Immunity => EffectKind::Immunity { to: Immunity::from_number(ints(0))?, versus: versus(1, 2) },
        _ => return None,
    })
}

/// The weapon that an effect is for, or none inside for all of them. An effect for a weapon that doesn't exist does nothing.
fn weapon(number: i32) -> Option<Option<WeaponPlace>> {
    if number == 0 { Some(None) } else { WeaponPlace::from_number(number).map(Some) }
}
