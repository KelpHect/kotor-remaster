//! What scripts ask about the sheet of a creature, and what they change in it.

use ke_frame::ObjectId;
use ke_rules::{Ability, Skill};
use ke_script::Action;

use crate::object::{Creature, Object, by_rules};
use crate::script::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetAbilityScore, |ctx: &mut Ctx<'_>, creature: ObjectId, ability: i32| {
        ask(ctx, creature, |creature| Some(creature.score(Ability::from_number(ability)?))).unwrap_or(0)
    });
    table.add(Action::GetAbilityModifier, |ctx: &mut Ctx<'_>, ability: i32, creature: ObjectId| {
        let modifier = |creature: &ke_rules::Creature<'_>| match Ability::from_number(ability)? {
            Ability::Dexterity => Some(creature.dexterity()),
            ability => Some(creature.modifier(ability)),
        };
        ask(ctx, creature, modifier).unwrap_or(0)
    });
    table.add(Action::GetHasSkill, |ctx: &mut Ctx<'_>, skill: i32, creature: ObjectId| {
        // To find, to mark and to take up a mine all belong to demolitions (K1 0x005af880).
        let skill = if matches!(skill, 100..=102) { Some(Skill::Demolitions) } else { Skill::from_number(skill) };
        let can = |creature: &ke_rules::Creature<'_>| skill.is_some_and(|skill| creature.can_use_skill(skill));
        by_rules(ctx.world, ctx.content, creature, can).unwrap_or(false)
    });
    table.add(Action::GetSkillRank, |ctx: &mut Ctx<'_>, skill: i32, creature: ObjectId| {
        let rank = |creature: &ke_rules::Creature<'_>| {
            Skill::from_number(skill).map_or(0, |skill| creature.skill(skill, None))
        };
        by_rules(ctx.world, ctx.content, creature, rank).unwrap_or(-1)
    });
    table.k2(Action::GetSkillRankBase, |ctx: &mut Ctx<'_>, skill: i32, creature: ObjectId| {
        let creature = ctx.world.objects.get(creature).and_then(Object::creature);
        let rank = |creature: &Creature| Skill::from_number(skill).map_or(0, |skill| creature.sheet.skills.get(skill));
        creature.map_or(-1, |creature| i32::from(rank(creature)))
    });
    table.add(Action::GetIsPlayableRacialType, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let race = || {
            let race = ctx.world.objects.get(creature)?.creature()?.sheet.race;
            let races = ctx.content.table("racialtypes")?;
            races.int(race.0.into(), races.column("PlayerRace"))
        };
        race().is_some_and(|playable| playable != 0)
    });
    // Other objects give -1 (K2 0x00699ff0).
    table.k2(Action::GetRacialSubType, |ctx: &mut Ctx<'_>, id: ObjectId| {
        let object = ctx.world.objects.get(id);
        object.map_or(0, |object| object.creature().map_or(-1, |creature| i32::from(creature.sheet.subrace)))
    });
    table.k2(Action::GetIsPlayerMadeCharacter, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let creature = ctx.world.objects.get(creature).and_then(Object::creature);
        creature.is_some_and(|creature| creature.membership.made_by_player)
    });

    // Bytes that turn over (K2 0x00686ff0).
    table.k2(Action::ModifyReflexSavingThrowBase, |ctx: &mut Ctx<'_>, creature: ObjectId, change: i32| {
        change_sheet(ctx, creature, |it| {
            it.sheet.save_bonuses.reflex = it.sheet.save_bonuses.reflex.wrapping_add(change as i8)
        });
    });
    table.k2(Action::ModifyFortitudeSavingThrowBase, |ctx: &mut Ctx<'_>, creature: ObjectId, change: i32| {
        change_sheet(ctx, creature, |it| {
            it.sheet.save_bonuses.fortitude = it.sheet.save_bonuses.fortitude.wrapping_add(change as i8);
        });
    });
    table.k2(Action::ModifyWillSavingThrowBase, |ctx: &mut Ctx<'_>, creature: ObjectId, change: i32| {
        change_sheet(ctx, creature, |it| {
            it.sheet.save_bonuses.will = it.sheet.save_bonuses.will.wrapping_add(change as i8)
        });
    });
    table.k2(Action::AdjustCreatureAttributes, adjust_creature_attributes);
    table.k2(Action::AdjustCreatureSkills, |ctx: &mut Ctx<'_>, creature: ObjectId, skill: i32, amount: i32| {
        if let Some(skill) = Skill::from_number(skill) {
            change_sheet(ctx, creature, |it| {
                let rank = i32::from(it.sheet.skills.get(skill)).wrapping_add(amount);
                it.sheet.skills.set(skill, rank as i8);
            });
        }
    });
}

fn ask<T>(ctx: &Ctx<'_>, id: ObjectId, ask: impl FnOnce(&ke_rules::Creature<'_>) -> Option<T>) -> Option<T> {
    by_rules(ctx.world, ctx.content, id, ask).flatten()
}

fn change_sheet(ctx: &mut Ctx<'_>, id: ObjectId, change: impl FnOnce(&mut Creature)) {
    if let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) {
        change(creature);
    }
}

/// Another constitution changes the hit points by as much as it changes the most there can be (K2 0x00686c80, 0x006b6850).
fn adjust_creature_attributes(ctx: &mut Ctx<'_>, id: ObjectId, ability: i32, amount: i32) {
    let Some(ability) = Ability::from_number(ability) else { return };
    let most = |ctx: &Ctx<'_>| by_rules(ctx.world, ctx.content, id, |creature| creature.max_hit_points());
    let before = most(ctx);
    change_sheet(ctx, id, |it| it.sheet.abilities[ability] = it.sheet.abilities[ability].wrapping_add(amount as u8));
    if let (Ability::Constitution, Some(before), Some(now)) = (ability, before, most(ctx))
        && let Some(object) = ctx.world.objects.get_mut(id)
    {
        (object.max_hit_points, object.hit_points) = (now, object.hit_points + now - before);
    }
}
