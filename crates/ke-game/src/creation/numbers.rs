use ke_frame::{DraftNumbers, ObjectId};
use ke_rules::{Abilities, Ability, ClassLevels, LevelUp, Rules, Save, Sheet, modifier};

use crate::content::Content;
use crate::object::by_rules;
use crate::world::World;

/// What the main page says about a new character on its first level (K1 0x006eac30). It leaves out what feats give.
pub(super) fn of_beginner(rules: &Rules, sheet: &Sheet) -> Option<DraftNumbers> {
    let current = sheet.current_class()?;
    let class = rules.class(current.class)?;
    let bonus = |ability: Ability| modifier(sheet.abilities[ability].into());
    Some(DraftNumbers {
        abilities: scores(sheet.abilities),
        hit_points: i32::from(class.hit_die) + bonus(Ability::Constitution),
        defence: 10 + bonus(Ability::Dexterity) + class.defence_bonus(current.level),
        saves: saves(rules, sheet),
    })
}

/// What it says about somebody who gets a new level (K1 0x006e7f70).
///
/// The hit points and the defence are those of the creature now, with what it wears, and what the level adds. The saving
/// throws are those that the classes and the abilities give, and the defence that the class adds is left out. A constitution
/// that an item raises counts for the levels before, but not for the new one, so the page can show too few hit points.
pub(super) fn of_level(
    world: &World,
    content: &Content,
    creature: ObjectId,
    level: &LevelUp<'_>,
) -> Option<DraftNumbers> {
    let rules = content.rules()?;
    let (sheet, before) = (level.sheet(), &world.objects.get(creature)?.creature()?.sheet);
    let now = by_rules(world, content, creature, |it| {
        (it.max_hit_points(), it.defence().total(), it.modifier(Ability::Constitution))
    });
    let (hit_points, defence, constitution_now) = now?;
    let bonus = |sheet: &Sheet, ability: Ability| modifier(sheet.abilities[ability].into());
    let constitution = bonus(sheet, Ability::Constitution);
    let hit_die = i32::from(rules.class(sheet.current_class()?.class)?.hit_die);
    let gain = hit_die + constitution + (constitution - constitution_now) * i32::from(before.level());
    Some(DraftNumbers {
        abilities: scores(sheet.abilities),
        hit_points: hit_points + gain.max(1),
        defence: defence + bonus(sheet, Ability::Dexterity) - bonus(before, Ability::Dexterity),
        saves: saves(rules, sheet),
    })
}

fn scores(abilities: Abilities) -> [u8; 6] {
    Ability::ALL.map(|ability| abilities[ability])
}

/// What the classes and the abilities give (K1 0x00648b30, 0x00648c90, 0x00648be0).
fn saves(rules: &Rules, sheet: &Sheet) -> [i32; 3] {
    let of_classes = |save| -> i32 {
        let bonus =
            |entry: &ClassLevels| rules.class(entry.class).map_or(0, |class| class.save_bonus(save, entry.level));
        sheet.classes.iter().map(bonus).sum()
    };
    let saves =
        [(Save::Fortitude, Ability::Constitution), (Save::Reflex, Ability::Dexterity), (Save::Will, Ability::Wisdom)];
    saves.map(|(save, ability)| of_classes(save) + modifier(sheet.abilities[ability].into()))
}
