//! The script actions that make effects. An effect does nothing until it is put on something.
//!
//! Each kind keeps its numbers in places of its own; `numbers.rs` reads them. What scripts may not ask for is cut to what the
//! original allows, or gives an effect that is none.

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_rules::DamageTypes;
use ke_script::{Action, Effect, Location};

use super::harm::damage_ints;
use super::numbers::{ALL_RACES, ALL_SKILLS};
use super::sight::is_beam;
use super::state::BLIND;
use super::{Kind, MAGICAL, NATURE, State, make, part_of};
use crate::script::{Ctx, Table};

/// An effect of the Force, or of something like it, by the object that runs the script.
fn magical(ctx: &mut Ctx<'_>, kind: Kind, ints: &[i32]) -> Effect {
    Effect { subtype: MAGICAL, ..plain(ctx, kind, ints) }
}

/// One of which the original doesn't say where it comes from, so that nothing dispels it.
fn plain(ctx: &mut Ctx<'_>, kind: Kind, ints: &[i32]) -> Effect {
    let maker = ctx.caller();
    make(ctx.world, maker, kind, ints)
}

/// One of which the original even forgets who made it.
fn nobodys(ctx: &mut Ctx<'_>, kind: Kind, ints: &[i32]) -> Effect {
    make(ctx.world, ObjectId::INVALID, kind, ints)
}

/// What scripts get for something that can't be. It isn't valid, and does nothing to anybody.
fn none(ctx: &mut Ctx<'_>) -> Effect {
    Effect::new(ctx.world.effects.name(), 0)
}

/// Where an effect that a script has made comes from.
type Origin = fn(&mut Ctx<'_>, Kind, &[i32]) -> Effect;

pub(crate) fn register(table: &mut Table) {
    register_plain(table);
    register_numbers(table);
    register_special(table);
}

/// Effects that need nothing or a single number, which stands in the first place.
fn register_plain(table: &mut Table) {
    /// Marks a state as one of a cutscene, from which almost nothing protects.
    const SCRIPTED: i32 = 1;
    let without: [(Action, Origin, Kind); 12] = [
        (Action::EffectAssuredHit, magical, Kind::AssuredHit),
        (Action::EffectEntangle, magical, Kind::Entangled),
        (Action::EffectKnockdown, magical, Kind::Knockdown),
        (Action::EffectHaste, magical, Kind::Haste),
        (Action::EffectForceFizzle, magical, Kind::ForceFizzle),
        (Action::EffectBodyFuel, magical, Kind::BodyFuel),
        (Action::EffectPsychicStatic, magical, Kind::PsychicStatic),
        (Action::EffectTrueSeeing, magical, Kind::TrueSeeing),
        (Action::EffectFury, plain, Kind::Fury),
        (Action::EffectForcePushed, plain, Kind::ForcePush),
        (Action::EffectSeeInvisible, magical, Kind::SeeInvisible),
        (Action::EffectForceSight, plain, Kind::ForceSight),
    ];
    for (action, origin, kind) in without {
        table.add(action, move |ctx: &mut Ctx<'_>| origin(ctx, kind, &[]));
    }
    let states: [(Action, Origin, State, i32); 15] = [
        (Action::EffectParalyze, magical, State::Paralysed, 0),
        (Action::EffectSleep, magical, State::Asleep, 0),
        (Action::EffectConfused, magical, State::Confused, 0),
        (Action::EffectFrightened, magical, State::Frightened, 0),
        (Action::EffectStunned, magical, State::Stunned, 0),
        (Action::EffectChoke, nobodys, State::Choked, 0),
        (Action::EffectHorrified, nobodys, State::Horrified, 0),
        (Action::EffectWhirlWind, nobodys, State::Whirled, 0),
        (Action::EffectDroidStun, nobodys, State::DroidStunned, 0),
        (Action::EffectCutSceneHorrified, magical, State::Horrified, SCRIPTED),
        (Action::EffectCutSceneParalyze, magical, State::Paralysed, SCRIPTED),
        (Action::EffectCutSceneStunned, magical, State::Stunned, SCRIPTED),
        (Action::EffectDroidConfused, magical, State::DroidConfused, 0),
        (Action::EffectMindTrick, magical, State::MindTricked, 0),
        (Action::EffectDroidScramble, magical, State::Scrambled, 0),
    ];
    for (action, origin, state, scripted) in states {
        table.add(action, move |ctx: &mut Ctx<'_>| origin(ctx, Kind::State, &[state as i32, scripted]));
    }
    table.k2(Action::EffectCrush, |ctx: &mut Ctx<'_>| nobodys(ctx, Kind::State, &[State::Crushed as i32]));

    table.k2(Action::EffectBlind, |ctx: &mut Ctx<'_>| plain(ctx, Kind::Blindness, &[BLIND]));

    let with_number: [(Action, Origin, Kind); 16] = [
        (Action::EffectMovementSpeedIncrease, magical, Kind::SpeedIncrease),
        (Action::EffectMovementSpeedDecrease, magical, Kind::SpeedDecrease),
        (Action::EffectForceResistanceIncrease, magical, Kind::ForceResistanceIncrease),
        (Action::EffectForceResistanceDecrease, magical, Kind::ForceResistanceDecrease),
        (Action::EffectBlasterDeflectionIncrease, magical, Kind::DeflectionIncrease),
        (Action::EffectBlasterDeflectionDecrease, magical, Kind::DeflectionDecrease),
        (Action::EffectPoison, magical, Kind::Poison),
        (Action::EffectForceShield, magical, Kind::ForceShield),
        (Action::EffectForceDrain, magical, Kind::ForceDrain),
        (Action::EffectDamageForcePoints, nobodys, Kind::ForcePointsLoss),
        (Action::EffectHealForcePoints, nobodys, Kind::ForcePointsGain),
        (Action::EffectForceBody, plain, Kind::ForceBody),
        (Action::EffectFPRegenModifier, plain, Kind::ForceRecovery),
        (Action::EffectVPRegenModifier, plain, Kind::HitPointRecovery),
        (Action::EffectDisguise, magical, Kind::Disguise),
        (Action::EffectFactionModifier, plain, Kind::FactionChange),
    ];
    for (action, origin, kind) in with_number {
        table.add(action, move |ctx: &mut Ctx<'_>, number: i32| origin(ctx, kind, &[number]));
    }
    // They do nothing with less than one point.
    let with_amount = [
        (Action::EffectHeal, Kind::Heal),
        (Action::EffectTemporaryHitpoints, Kind::LentHitPoints),
        (Action::EffectTemporaryForcePoints, Kind::LentForcePoints),
    ];
    for (action, kind) in with_amount {
        table.add(
            action,
            move |ctx: &mut Ctx<'_>, amount: i32| {
                if amount > 0 { magical(ctx, kind, &[amount]) } else { none(ctx) }
            },
        );
    }
}

/// Effects that change numbers.
fn register_numbers(table: &mut Table) {
    let changes = |increase, decrease, kinds: (Kind, Kind)| [(increase, kinds.0), (decrease, kinds.1)];

    let abilities = (Kind::AbilityIncrease, Kind::AbilityDecrease);
    for (action, kind) in changes(Action::EffectAbilityIncrease, Action::EffectAbilityDecrease, abilities) {
        table.add(action, move |ctx: &mut Ctx<'_>, ability: i32, amount: i32| {
            magical(ctx, kind, &[if ability < 6 { ability } else { 0 }, amount])
        });
    }
    let attacks = (Kind::AttackIncrease, Kind::AttackDecrease);
    for (action, kind) in changes(Action::EffectAttackIncrease, Action::EffectAttackDecrease, attacks) {
        table.add(action, move |ctx: &mut Ctx<'_>, amount: i32, weapon: i32| {
            magical(ctx, kind, &[amount, if weapon < 8 { weapon } else { 0 }, ALL_RACES])
        });
    }
    let damages = (Kind::DamageIncrease, Kind::DamageDecrease);
    for (action, kind) in changes(Action::EffectDamageIncrease, Action::EffectDamageDecrease, damages) {
        table.add(action, move |ctx: &mut Ctx<'_>, row: i32, types: i32| {
            magical(ctx, kind, &[bonus_row(row), known_types(types), ALL_RACES])
        });
    }
    let defences = (Kind::DefenceIncrease, Kind::DefenceDecrease);
    for (action, kind) in changes(Action::EffectACIncrease, Action::EffectACDecrease, defences) {
        table.add(action, move |ctx: &mut Ctx<'_>, amount: i32, part: i32, types: i32| {
            magical(ctx, kind, &[if part > 4 { 0 } else { part }, amount, ALL_RACES, 0, 0, types])
        });
    }
    let saves = (Kind::SaveIncrease, Kind::SaveDecrease);
    for (action, kind) in changes(Action::EffectSavingThrowIncrease, Action::EffectSavingThrowDecrease, saves) {
        table.add(action, move |ctx: &mut Ctx<'_>, save: i32, amount: i32, danger: i32| {
            magical(ctx, kind, &[amount, if save < 4 { save } else { 0 }, danger, ALL_RACES])
        });
    }
    // The original takes the number of the first skill, computer use, for a mistake.
    let skills = (Kind::SkillIncrease, Kind::SkillDecrease);
    for (action, kind) in changes(Action::EffectSkillIncrease, Action::EffectSkillDecrease, skills) {
        table.add(action, move |ctx: &mut Ctx<'_>, skill: i32, amount: i32| {
            if (1..8).contains(&skill) || skill == ALL_SKILLS {
                magical(ctx, kind, &[skill, amount, ALL_RACES])
            } else {
                none(ctx)
            }
        });
    }
    let immunities = [
        (Action::EffectDamageImmunityIncrease, Kind::DamageImmunityIncrease, 0),
        (Action::EffectDamageImmunityDecrease, Kind::DamageImmunityDecrease, -100),
    ];
    for (action, kind, least) in immunities {
        table.add(action, move |ctx: &mut Ctx<'_>, types: i32, percent: i32| {
            magical(ctx, kind, &[known_types(types), percent.clamp(least, 100)])
        });
    }
    table.add(Action::EffectDamageResistance, |ctx: &mut Ctx<'_>, types: i32, amount: i32, limit: i32| {
        magical(ctx, Kind::DamageResistance, &[types, amount, limit])
    });
    table.add(Action::EffectDamageReduction, |ctx: &mut Ctx<'_>, amount: i32, power: i32, limit: i32| {
        let power = if power > 6 { 0 } else { power };
        magical(ctx, Kind::DamageReduction, &[amount.max(0), power.max(0), limit.max(0)])
    });
    table.add(Action::EffectImmunity, |ctx: &mut Ctx<'_>, danger: i32| {
        magical(ctx, Kind::Immunity, &[danger.clamp(0, 33), ALL_RACES])
    });
    table.add(Action::EffectRegenerate, |ctx: &mut Ctx<'_>, amount: i32, seconds: f32| {
        magical(ctx, Kind::Regenerate, &[amount, (f64::from(seconds) * 1000.0) as i32])
    });
}

/// Rows of `iprp_damagecost.2da` that scripts may use.
fn bonus_row(row: i32) -> i32 {
    if (1..=10).contains(&row) { row } else { 0 }
}

/// Kinds of damage that scripts may use. Anything above them counts as damage against which nothing is made.
fn known_types(types: i32) -> i32 {
    if types > 0x2000 { DamageTypes::UNIVERSAL.bits().into() } else { types }
}

/// Everything else.
fn register_special(table: &mut Table) {
    table.add(Action::EffectDamage, |ctx: &mut Ctx<'_>, amount: i32, types: i32, power: i32| {
        let amount = if amount > 10_000 { 1 } else { amount };
        let types = if types < 0 { DamageTypes::UNIVERSAL.bits().into() } else { known_types(types) };
        let power = if power > 6 { 0 } else { power };
        magical(ctx, Kind::Damage, &damage_ints(DamageTypes::from_bits(types as u16), amount, power))
    });
    table.add(Action::EffectDeath, |ctx: &mut Ctx<'_>, is_spectacular: i32, is_told: i32, stays: Option<i32>| {
        magical(ctx, Kind::Death, &[is_spectacular, is_told, stays.unwrap_or(0)])
    });
    table.k1(Action::EffectResurrection, |ctx: &mut Ctx<'_>| magical(ctx, Kind::Resurrection, &[]));
    table
        .k2(Action::EffectResurrection, |ctx: &mut Ctx<'_>, percent: i32| magical(ctx, Kind::Resurrection, &[percent]));
    table.add(Action::EffectVisualEffect, |ctx: &mut Ctx<'_>, row: i32, misses: i32| {
        magical(ctx, Kind::Visual, &[row, 0, misses])
    });
    table.add(Action::EffectBeam, |ctx: &mut Ctx<'_>, row: i32, source: ObjectId, node: i32, misses: i32| {
        if !is_beam(row) {
            return none(ctx);
        }
        let mut beam = magical(ctx, Kind::Beam, &[row, node, misses]);
        beam.objects[0] = source;
        beam
    });
    table.add(Action::EffectForcePushTargeted, |ctx: &mut Ctx<'_>, center: Arc<Location>, ignores_walls: i32| {
        let mut push = plain(ctx, Kind::ForcePush, &[1, ignores_walls]);
        [push.floats[0], push.floats[1], push.floats[2]] = center.position.to_array();
        push
    });
    // Both forget whether the better kind is meant (K1 0x005353f0, K2 0x006784d0).
    table.add(
        Action::EffectLightsaberThrow,
        |ctx: &mut Ctx<'_>, first: ObjectId, second: ObjectId, third: ObjectId, _is_advanced: i32| {
            let mut throw = nobodys(ctx, Kind::LightsaberThrow, &[]);
            [throw.objects[0], throw.objects[1], throw.objects[2]] = [first, second, third];
            throw
        },
    );
    table.add(Action::EffectForceJump, |ctx: &mut Ctx<'_>, target: ObjectId, is_advanced: i32| {
        let mut jump = plain(ctx, Kind::ForceJump, &[is_advanced]);
        jump.objects[0] = target;
        jump
    });
    table.add(Action::EffectForceResisted, |ctx: &mut Ctx<'_>, source: ObjectId| {
        let mut resisted = magical(ctx, Kind::ForceResisted, &[]);
        resisted.objects[0] = source;
        resisted
    });
    table.add(Action::EffectAssuredDeflection, |ctx: &mut Ctx<'_>, returns: i32| {
        magical(ctx, Kind::AssuredDeflection, &[returns])
    });
    table.add(Action::EffectModifyAttacks, |ctx: &mut Ctx<'_>, count: i32| {
        if count <= 5 { magical(ctx, Kind::ExtraAttacks, &[count]) } else { none(ctx) }
    });
    table.add(Action::EffectInvisibility, |ctx: &mut Ctx<'_>, mode: i32| {
        if matches!(mode, 1 | 2 | 4) { magical(ctx, Kind::Invisibility, &[mode, ALL_RACES]) } else { none(ctx) }
    });
    // Both are concealment for the original. The one that should make the creature miss counts only against race 0.
    for (action, race) in [(Action::EffectConcealment, ALL_RACES), (Action::EffectMissChance, 0)] {
        table.add(action, move |ctx: &mut Ctx<'_>, percent: i32| {
            if (1..=100).contains(&percent) { magical(ctx, Kind::Concealment, &[percent, race]) } else { none(ctx) }
        });
    }
    table.add(Action::EffectSpellImmunity, |ctx: &mut Ctx<'_>, power: i32| {
        let count = ctx.content.table("spells").map_or(0, |table| table.rows() as i32);
        if (-1..=count).contains(&power) { magical(ctx, Kind::PowerImmunity, &[power]) } else { none(ctx) }
    });
    table.add(Action::EffectSpellLevelAbsorption, |ctx: &mut Ctx<'_>, level: i32, total: i32, school: i32| {
        if (-1..=9).contains(&level) {
            magical(ctx, Kind::PowerAbsorption, &[level, total, school, i32::from(total == 0)])
        } else {
            none(ctx)
        }
    });
    table.add(Action::EffectDamageShield, |ctx: &mut Ctx<'_>, amount: i32, bonus: i32, types: i32| {
        let amount = if amount > 10_000 { 1 } else { amount };
        magical(ctx, Kind::DamageShield, &[amount, bonus_row(bonus), known_types(types)])
    });
    register_changes(table);
}

/// Actions that make an effect out of another one.
fn register_changes(table: &mut Table) {
    // The first effect works first (K1 0x00532f80).
    table.add(Action::EffectLinkEffects, |ctx: &mut Ctx<'_>, child: Arc<Effect>, parent: Arc<Effect>| Effect {
        links: [Some(child), Some(parent)],
        ..magical(ctx, Kind::Link, &[])
    });
    // The icon and the link have the name of the effect (K1 0x005475a0).
    table.add(Action::SetEffectIcon, |ctx: &mut Ctx<'_>, effect: Arc<Effect>, row: i32| {
        let maker = ctx.caller();
        let exposed = |kind, ints: &[i32]| Effect { exposed: true, creator: maker, ..part_of(&effect, kind, ints) };
        let icon = Arc::new(exposed(Kind::Icon, &[row]));
        Effect { links: [Some(icon), Some(Arc::clone(&effect))], ..exposed(Kind::Link, &[]) }
    });
    let natures =
        [(Action::MagicalEffect, MAGICAL), (Action::SupernaturalEffect, 0x10), (Action::ExtraordinaryEffect, 0x18)];
    for (action, nature) in natures {
        table.add(action, move |_: &mut Ctx<'_>, effect: Arc<Effect>| Effect {
            subtype: effect.subtype & !NATURE | nature,
            ..Effect::clone(&effect)
        });
    }
    table.add(Action::VersusRacialTypeEffect, |_: &mut Ctx<'_>, effect: Arc<Effect>, race: i32| {
        let place = match Kind::from_number(effect.kind) {
            Some(Kind::Sanctuary | Kind::Invisibility | Kind::Concealment | Kind::Immunity) => Some(1),
            Some(kind) if is_versus(kind) => Some(2),
            Some(Kind::SaveIncrease | Kind::SaveDecrease) => Some(3),
            _ => None,
        };
        with_ints(effect, place.filter(|_| race <= ALL_RACES), &[race])
    });
    table.add(Action::VersusAlignmentEffect, |_: &mut Ctx<'_>, effect: Arc<Effect>, order: i32, side: i32| {
        // An order that doesn't exist keeps the original from doing anything.
        let kind = Kind::from_number(effect.kind).filter(|_| order < 4);
        match kind {
            Some(Kind::Sanctuary | Kind::Invisibility) => with_ints(effect, Some(3), &[side]),
            Some(Kind::Concealment | Kind::Immunity) => with_ints(effect, Some(2), &[order, side]),
            Some(kind) if is_versus(kind) => with_ints(effect, Some(3), &[order, side]),
            Some(Kind::SaveIncrease | Kind::SaveDecrease) => with_ints(effect, Some(4), &[order, side]),
            _ => with_ints(effect, None, &[]),
        }
    });
    // The original forgot to write it (K1 0x00545470).
    table.add(Action::VersusTrapEffect, |_: &mut Ctx<'_>, effect: Arc<Effect>| Effect::clone(&effect));
}

/// Whether an effect of this kind says from its third place on against whom it counts: race, order and side.
fn is_versus(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::AttackIncrease
            | Kind::AttackDecrease
            | Kind::DamageIncrease
            | Kind::DamageDecrease
            | Kind::DefenceIncrease
            | Kind::DefenceDecrease
            | Kind::SkillIncrease
            | Kind::SkillDecrease
    )
}

/// The effect with other numbers from a place on.
fn with_ints(effect: Arc<Effect>, place: Option<usize>, ints: &[i32]) -> Effect {
    let mut effect = Arc::unwrap_or_clone(effect);
    if let Some(places) = place.and_then(|place| effect.ints.get_mut(place..place + ints.len())) {
        places.copy_from_slice(ints);
    }
    effect
}
