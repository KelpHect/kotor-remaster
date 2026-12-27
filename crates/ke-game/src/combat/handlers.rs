//! Script actions about fights.

use std::collections::VecDeque;

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::{AttackResult, Danger, Deflection, FeatId, Save, SaveResult, Touch};
use ke_script::Action;

use super::harm::{damage_factor, set_hit_points, side};
use super::{Assault, Deed, Order, Scripted, State, alert, is_out, log, order_attack, stand_down, state, state_mut};
use crate::faction;
use crate::movement;
use crate::object::{Object, ObjectType, by_rules};
use crate::party::stealth;
use crate::script::{Ctx, Table};
use crate::task::{self, Task};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ActionAttack, |ctx: &mut Ctx<'_>, target: ObjectId, _passive: bool| {
        order_attack(ctx, ctx.caller(), Assault::on(target));
    });
    table.add(Action::CutsceneAttack, cutscene_attack);
    table.add(Action::CancelCombat, |ctx: &mut Ctx<'_>, id: ObjectId| alert::cancel(ctx, id));
    for (action, order) in [
        (Action::SurrenderToEnemies, None),
        (Action::SurrenderRetainBuffs, None),
        (Action::ActionSurrenderToEnemies, Some(Order::Surrender)),
    ] {
        table.add(action, move |ctx: &mut Ctx<'_>| surrender(ctx, order.clone()));
    }
    table.add(Action::SurrenderByFaction, surrender_by_faction);
    targets(table);
    past(table);
    points(table);
    saving_throws(table);
    touches(table);
    second_game(table);
}

/// Whether somebody touches somebody else: 0, 1, or 2 for a critical hit. The original also writes a line into the log.
fn touches(table: &mut Table) {
    for (action, reach) in [(Action::TouchAttackMelee, Touch::Melee), (Action::TouchAttackRanged, Touch::Ranged)] {
        table.add(action, move |ctx: &mut Ctx<'_>, target: ObjectId, _is_told: i32| touch(ctx, target, reach));
    }
}

/// Nobody misses a door or a placeable (K1 0x00548ca0, K2 0x006710d0).
fn touch(ctx: &mut Ctx<'_>, target: ObjectId, reach: Touch) -> i32 {
    let id = ctx.caller();
    let (Some(me), Some(them)) = (ctx.world.objects.get(id), ctx.world.objects.get(target)) else { return 0 };
    if me.creature().is_none() {
        return 0;
    }
    if them.creature().is_none() {
        return i32::from(matches!(them.object_type(), ObjectType::Door | ObjectType::Placeable));
    }
    let is_faced = them.orientation.dot(me.orientation) <= 0.0;
    let deflection = if is_faced { Deflection::Possible } else { Deflection::Impossible };
    let mut random = ctx.world.random.combat.clone();
    let result = by_rules(ctx.world, ctx.content, target, |them| {
        let mut dice = || random.draw() as u16;
        by_rules(ctx.world, ctx.content, id, |me| me.roll_touch(them, reach, deflection, &mut dice))
    });
    ctx.world.random.combat = random;
    match result.flatten() {
        Some(AttackResult::Critical) => 2,
        Some(AttackResult::Hit) => 1,
        _ => 0,
    }
}

/// Whom creatures fight.
fn targets(table: &mut Table) {
    table.k1(Action::GetIsInCombat, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).is_some_and(State::is_alert));
    table.k2(Action::GetIsInCombat, |ctx: &mut Ctx<'_>, id: ObjectId, is_real: bool| {
        of(ctx, id).and_then(|state| state.alert).is_some_and(|alert| !is_real || !alert.is_fake)
    });
    table.add(Action::GetAttackTarget, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map(|state| state.targets.attacked).unwrap_or_default()
    });
    table.add(Action::GetAttemptedAttackTarget, |ctx: &mut Ctx<'_>| {
        of(ctx, ctx.caller()).map(|state| state.targets.chosen).unwrap_or_default()
    });
    table.add(Action::GetSpellTarget, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map(|state| state.targets.powered).unwrap_or_default()
    });
    table.add(Action::GetAttemptedSpellTarget, |ctx: &mut Ctx<'_>| {
        of(ctx, ctx.caller()).map(|state| state.targets.chosen_for_power).unwrap_or_default()
    });
    table.add(Action::GetGoingToBeAttackedBy, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map(|state| state.targets.attacker).unwrap_or_default()
    });
    table.add(Action::GetFirstAttacker, |ctx: &mut Ctx<'_>, id: ObjectId| {
        let is_against =
            |other: &&Object| other.creature().is_some_and(|creature| creature.combat.targets.attacked == id);
        let attackers: VecDeque<ObjectId> =
            ctx.world.objects.of_type(ObjectType::Creature).filter(is_against).map(Object::id).collect();
        next_attacker(ctx, id, Some(attackers))
    });
    table.add(Action::GetNextAttacker, |ctx: &mut Ctx<'_>, id: ObjectId| next_attacker(ctx, id, None));
}

/// What happened in a fight, and who did it.
fn past(table: &mut Table) {
    table.add(Action::GetLastAttacker, |ctx: &mut Ctx<'_>, id: ObjectId| {
        ctx.world.objects.get(id).map(|object| object.harm.attacker).unwrap_or_default()
    });
    table.add(Action::GetLastHostileActor, last_hostile_actor);
    table.add(Action::GetLastDamager, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map(|object| object.harm.damager).unwrap_or_default()
    });
    table.add(Action::GetLastKiller, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map(|object| object.harm.killer).unwrap_or_default()
    });
    table.add(Action::GetLastAttackType, last_attack_type);
    // Nothing ever sets a mode, so there are only the two answers of the original for that (K1 0x0053a9e0).
    table.add(Action::GetLastAttackMode, |ctx: &mut Ctx<'_>, id: ObjectId| {
        if of(ctx, id).is_some_and(State::is_alert) { 0 } else { ObjectId::INVALID.raw() as i32 }
    });
    table.add(Action::GetLastWeaponUsed, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map(|state| state.weapon).unwrap_or_default()
    });
    table.add(Action::GetLastHostileTarget, |ctx: &mut Ctx<'_>, id: ObjectId| last_deed(ctx, id).target);
    table.add(Action::GetLastAttackAction, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(0, |state| state.last_deed.kind.map_or(-1, |kind| kind as i32))
    });
    table.add(Action::GetLastCombatFeatUsed, |ctx: &mut Ctx<'_>, id: ObjectId| {
        last_deed(ctx, id).feat.map_or(0, |feat| feat.0.into())
    });
    // The original never notes the result (K1 0x0053aad0).
    table.add(Action::GetLastAttackResult, |_: &mut Ctx<'_>, _: ObjectId| 0);
    // It is about orders to companions that these games don't have, and gives nothing back (K1 0x0053b550).
    table.add(Action::GetLastAssociateCommand, |_: &mut Ctx<'_>| ());
    // The original has these for games of many players. Only the first is ever set (K1 0x0053f800).
    table.add(Action::GetLastPlayerDied, |ctx: &mut Ctx<'_>| ctx.world.combat.fallen);
    table.add(Action::GetLastPlayerDying, |_: &mut Ctx<'_>| ObjectId::INVALID);
    table.add(Action::GetLastRespawnButtonPresser, |_: &mut Ctx<'_>| ObjectId::INVALID);
    table.add(Action::GetDamageDealtByType, damage_dealt_by_type);
    table.add(Action::GetTotalDamageDealt, |ctx: &mut Ctx<'_>| {
        let Some(object) = ctx.world.objects.get(ctx.caller()) else { return 0 };
        let damage = &object.harm.damage;
        // The original adds up all kinds and the sum of them, so the answer is twice the damage (K1 0x0053e120).
        (0..KINDS).map(|kind| damage.of_kind(kind).max(0)).sum::<i32>() + damage.total.max(0)
    });
}

/// How many kinds of damage there are.
const KINDS: usize = 14;

/// How much damage of one kind the caller took last, or -1 for none. Kinds without a number for scripts and several at
/// once are 0 (K1 0x00537250, 0x004cafe0).
fn damage_dealt_by_type(ctx: &mut Ctx<'_>, kind: i32) -> i32 {
    let Some(object) = ctx.world.objects.get(ctx.caller()) else { return 0 };
    if !(1..1024).contains(&kind) || kind.count_ones() != 1 {
        return 0;
    }
    match object.harm.damage.of_kind(kind.trailing_zeros() as usize) {
        0 => -1,
        amount => amount,
    }
}

/// Hit points, and what the difficulty does to them.
fn points(table: &mut Table) {
    // About nothing the original answers with the number of the object it was asked about (K1 0x00545f10).
    table.add(Action::GetMinOneHP, |ctx: &mut Ctx<'_>, id: ObjectId| {
        ctx.world.objects.get(id).map_or(id.raw() as i32, |object| object.immortal.into())
    });
    table.add(Action::SetMaxHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId, points: i32| {
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.max_hit_points = points;
            set_hit_points(object, points);
        }
    });
    table.add(Action::GetAC, defence);
    // The server of K1 always plays at the middle of three difficulties (K1 0x004b1b00). K2 answers with the player's.
    table.k1(Action::GetGameDifficulty, |_: &mut Ctx<'_>| 2);
    table.k2(Action::GetGameDifficulty, |ctx: &mut Ctx<'_>| i32::from(ctx.world.combat.difficulty));
    table.add(Action::GetDifficultyModifier, |ctx: &mut Ctx<'_>| damage_factor(ctx.world, ctx.content));
}

fn saving_throws(table: &mut Table) {
    for (action, save) in
        [(Action::FortitudeSave, Save::Fortitude), (Action::ReflexSave, Save::Reflex), (Action::WillSave, Save::Will)]
    {
        table.add(action, move |ctx: &mut Ctx<'_>, id: ObjectId, difficulty: i32, danger: i32, from: ObjectId| {
            match throw(ctx, id, save, difficulty, danger, from) {
                Some(SaveResult::Saved) => 1,
                Some(SaveResult::Immune) => 2,
                Some(SaveResult::Failed) | None => 0,
            }
        });
    }
    for (action, save) in [
        (Action::GetFortitudeSavingThrow, Save::Fortitude),
        (Action::GetReflexSavingThrow, Save::Reflex),
        (Action::GetWillSavingThrow, Save::Will),
    ] {
        table.add(action, move |ctx: &mut Ctx<'_>, id: ObjectId| {
            by_rules(ctx.world, ctx.content, id, |it| it.save(save, None, None)).unwrap_or(0)
        });
    }
    // Half the damage for whom gets out of the way (K1 0x0053cc30).
    table.add(
        Action::GetReflexAdjustedDamage,
        |ctx: &mut Ctx<'_>, damage: i32, id: ObjectId, difficulty: i32, danger: i32, from: ObjectId| match throw(
            ctx,
            id,
            Save::Reflex,
            difficulty,
            danger,
            from,
        ) {
            Some(SaveResult::Saved | SaveResult::Immune) => damage / 2,
            Some(SaveResult::Failed) | None => damage,
        },
    );
}

/// What only K2 has.
fn second_game(table: &mut Table) {
    table.add(Action::SetFakeCombatState, alert::pretend);
    table.add(Action::IsStealthed, |ctx: &mut Ctx<'_>, id: ObjectId| stealth::is_hidden(ctx.world, id));
    // The order for it exists, but no screen gives it (K2 0x0065be70).
    table.add(Action::IsInTotalDefense, |_: &mut Ctx<'_>, _: ObjectId| false);
    table.add(Action::SetHealTarget, |ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId| {
        if let Some(state) = state_mut(&mut ctx.world.objects, id) {
            state.heals = target;
        }
    });
    table.add(Action::GetHealTarget, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map(|state| state.heals).unwrap_or_default()
    });
    table.add(Action::HasLineOfSight, |ctx: &mut Ctx<'_>, from: Vec3, to: Vec3, first: ObjectId, second: ObjectId| {
        movement::sees(ctx.world, ctx.content, from, to, [first, second])
    });
    table.add(Action::SetForfeitConditions, |ctx: &mut Ctx<'_>, forbidden: i32| {
        ctx.world.combat.terms.forbidden = forbidden;
    });
    table.add(Action::GetLastForfeitViolation, |ctx: &mut Ctx<'_>| ctx.world.combat.terms.broken);
    table.add(Action::GetObjectPersonalSpace, |ctx: &mut Ctx<'_>, id: ObjectId| {
        let creature = ctx.world.objects.get(id).and_then(Object::creature);
        creature.map_or(0.0, |creature| ctx.content.bodies().body(creature.appearance).space)
    });
    // It asks for tasks of any kind (K2 0x0069c200).
    table.add(Action::GetCombatActionsPending, |ctx: &mut Ctx<'_>, id: ObjectId| {
        let creature = ctx.world.objects.get(id).filter(|object| object.creature().is_some());
        creature.is_some_and(|creature| !creature.tasks.is_empty())
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a State> {
    state(&ctx.world.objects, id)
}

fn last_deed(ctx: &Ctx<'_>, id: ObjectId) -> Deed {
    of(ctx, id).map(|state| state.last_deed).unwrap_or_default()
}

/// An attack whose clip, result and damage the script decides (K1 0x004f9fb0).
fn cutscene_attack(ctx: &mut Ctx<'_>, target: ObjectId, clip: i32, result: i32, damage: i32) {
    let assault = Assault { script: Some(Scripted { clip, result, damage }), ..Assault::on(target) };
    order_attack(ctx, ctx.caller(), assault);
}

/// The creature that runs the script gives up. The player's character can't.
fn surrender(ctx: &mut Ctx<'_>, order: Option<Order>) {
    let id = ctx.caller();
    if ctx.world.party.player == id {
        return;
    }
    match (order, ctx.world.objects.get_mut(id)) {
        (Some(order), Some(object)) if object.creature().is_some() => object.tasks.push(Task::Combat(order)),
        (None, Some(object)) if object.creature().is_some() => alert::surrender(ctx, id),
        _ => {}
    }
}

/// All creatures of a faction go over to another one and leave their fights (K1 0x00546340).
fn surrender_by_faction(ctx: &mut Ctx<'_>, from: i32, to: i32) {
    let world = &*ctx.world;
    let creatures = world.objects.of_type(ObjectType::Creature);
    let members: Vec<ObjectId> = creatures.filter(|creature| side(world, creature) == from).map(Object::id).collect();
    for id in members {
        faction::join(ctx.world, id, to);
        stand_down(ctx, id);
        task::clear(ctx.world, id);
        alert::pacify(ctx, id);
    }
}

/// The next of those who attack a creature. The list is that of the first question (K1 0x005ba400).
fn next_attacker(ctx: &mut Ctx<'_>, id: ObjectId, attackers: Option<VecDeque<ObjectId>>) -> ObjectId {
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return ObjectId::INVALID };
    if let Some(attackers) = attackers {
        state.attackers = attackers;
    }
    state.attackers.pop_front().unwrap_or_default()
}

/// Who last did something hostile and can still answer for it (K1 0x0053af40).
fn last_hostile_actor(ctx: &mut Ctx<'_>, id: ObjectId) -> ObjectId {
    let Some(object) = ctx.world.objects.get(id) else { return ObjectId::INVALID };
    let actor = object.harm.hostile;
    let is_creature = ctx.world.objects.get(actor).is_some_and(|actor| actor.creature().is_some());
    if !object.plot && is_creature && !is_out(ctx.world, actor) {
        return actor;
    }
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.harm.hostile = ObjectId::INVALID;
    }
    ObjectId::INVALID
}

/// The way in which a creature was last attacked, as far as the original has a number for it (K1 0x0053abb0).
fn last_attack_type(ctx: &mut Ctx<'_>, id: ObjectId) -> i32 {
    let is_alert = of(ctx, id).is_some_and(State::is_alert);
    let feat = ctx.world.objects.get(id).filter(|_| is_alert).and_then(|object| object.harm.feat);
    match feat {
        Some(FeatId::FLURRY) => 9,
        Some(FeatId::RAPID_SHOT) => 10,
        _ => 0,
    }
}

/// The defence of a creature. Items, doors and placeables have none, and nothing else can be asked (K1 0x00536410).
fn defence(ctx: &mut Ctx<'_>, id: ObjectId, _for_future_use: i32) -> i32 {
    match ctx.world.objects.get(id).map(Object::object_type) {
        Some(ObjectType::Creature) => by_rules(ctx.world, ctx.content, id, |it| it.defence().total()).unwrap_or(0),
        Some(ObjectType::Item | ObjectType::Door | ObjectType::Placeable) => 0,
        _ => -1,
    }
}

/// A saving throw of a creature against something that `from` does.
fn throw(
    ctx: &mut Ctx<'_>,
    id: ObjectId,
    save: Save,
    difficulty: i32,
    danger: i32,
    from: ObjectId,
) -> Option<SaveResult> {
    let mut random = ctx.world.random.combat.clone();
    let opponent = by_rules(ctx.world, ctx.content, from, |it| it.as_opponent());
    let danger = Danger::from_number(danger);
    let roll = by_rules(ctx.world, ctx.content, id, |it| {
        it.roll_save(save, difficulty, danger, opponent, &mut || random.draw() as u16)
    });
    ctx.world.random.combat = random;
    if let Some(roll) = &roll {
        log::tell_save(ctx, id, from, roll);
    }
    roll.map(|roll| roll.result)
}
