use std::error::Error;
use std::fmt;

use crate::{
    Abilities, Alignment, BaseItemId, ClassId, ClassLevels, FeatId, Growth, Item, ItemKey, ItemProperty, LevelDice,
    PowerId, RawProperty, Rules, SaveBonuses, Sheet, Skill, SkillRanks,
};
use ke_formats::objects::{Utc, Uti};

/// Why nobody can be made from a template. The original leaves such a creature out. K1 0x005afce0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetError {
    UnknownRace(u8),
    NoClass,
    UnknownClass(i32),
    /// The two classes are the same.
    SameClassTwice(ClassId),
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRace(race) => write!(f, "there is no race {race}"),
            Self::NoClass => write!(f, "it has no class"),
            Self::UnknownClass(class) => write!(f, "there is no class {class}"),
            Self::SameClassTwice(class) => write!(f, "it has the class {} twice", class.0),
        }
    }
}

impl Error for SheetError {}

impl Rules {
    /// The sheet of a creature from its template or from a saved game. K1 0x005afce0.
    ///
    /// # Errors
    ///
    /// Fails when the race or a class makes no sense.
    pub fn read_sheet(&self, from: &Utc) -> Result<Sheet, SheetError> {
        let race = self.race(from.race).ok_or(SheetError::UnknownRace(from.race))?;
        let mut classes: Vec<ClassLevels> = Vec::new();
        for entry in &from.classes {
            let class = u8::try_from(entry.class).ok().map(ClassId).filter(|class| self.class(*class).is_some());
            let class = class.ok_or(SheetError::UnknownClass(entry.class))?;
            if classes.iter().any(|other| other.class == class) {
                return Err(SheetError::SameClassTwice(class));
            }
            let powers = entry.powers.iter().copied().map(PowerId).collect();
            classes.push(ClassLevels { class, level: entry.level as u8, drained: 0, powers });
        }
        if classes.is_empty() {
            return Err(SheetError::NoClass);
        }
        let mut skills = SkillRanks::default();
        for (skill, rank) in Skill::ALL.into_iter().zip(&from.skills) {
            skills.set(skill, *rank as i8);
        }
        let growth = if from.is_player {
            let level = classes.iter().map(|entry| usize::from(entry.level)).sum::<usize>();
            let dice = from.levels.iter().map(|level| LevelDice { hit_die: level.hit_die, force_die: level.force_die });
            Growth::Levels(dice.take(level).collect())
        } else {
            Growth::Total { hit_points: from.hit_points.into(), force_points: from.force_points.into() }
        };
        let mut sheet = Sheet {
            race,
            subrace: from.subrace,
            abilities: Abilities::new(from.abilities),
            classes,
            feats: Vec::new(),
            skills,
            skill_points: from.skill_points,
            alignment: Alignment::new(from.good_evil.into()),
            experience: from.experience,
            natural_defence: from.natural_armor,
            save_bonuses: SaveBonuses {
                fortitude: from.fortitude_bonus as i8,
                reflex: from.reflex_bonus as i8,
                will: from.will_bonus as i8,
            },
            growth,
            bonus_force_points: from.k2.bonus_force_points,
        };
        from.feats.iter().for_each(|feat| sheet.learn(FeatId(*feat)));
        Ok(sheet)
    }

    /// An item from its template or from a saved game, without the properties that do nothing. K1 0x0055fcd0.
    pub fn read_item(&self, key: ItemKey, from: &Uti) -> Item {
        let properties = from.properties.iter().filter_map(|entry| {
            let raw = RawProperty {
                name: entry.property,
                subtype: entry.subtype,
                cost_table: entry.cost_table,
                cost_value: entry.cost_value,
                param1_value: entry.parameter_value,
            };
            Some(ItemProperty { property: self.property(&raw)?, upgrade: entry.upgrade })
        });
        Item {
            key,
            base: BaseItemId(u16::try_from(from.base_item).unwrap_or(u16::MAX)),
            properties: properties.collect(),
            upgrades: from.upgrades,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rules;
    use crate::{Ability, DamageTypes, Property, Race};
    use ke_formats::CodePage;
    use ke_formats::gff::Struct;
    use ke_formats::objects::{self, CreatureClass, CreatureLevel};

    fn class(class: i32, level: i16, powers: &[u16]) -> CreatureClass {
        CreatureClass { class, level, powers: powers.to_vec() }
    }

    fn template(classes: Vec<CreatureClass>) -> Utc {
        Utc {
            is_player: false,
            classes,
            abilities: [10, 10, 10, 10, 15, 10],
            good_evil: 100,
            hit_points: 24,
            force_points: 8,
            reflex_bonus: -2,
            feats: vec![4, 1, 4],
            skills: vec![3, 0, 5],
            ..Utc::read(&Struct::new(0), CodePage::Western)
        }
    }

    #[test]
    fn a_template_has_what_is_stored_of_a_creature() {
        let sheet = rules().read_sheet(&template(vec![class(3, 4, &[1, 3]), class(0, 2, &[])])).expect("a creature");
        assert_eq!((sheet.level(), sheet.classes[0].powers.len(), sheet.race), (6, 2, Race::HUMAN));
        assert_eq!((sheet.abilities[Ability::Wisdom], sheet.alignment.value()), (15, 100));
        assert_eq!(sheet.save_bonuses, SaveBonuses { fortitude: 0, reflex: -2, will: 0 });
        assert_eq!(sheet.growth, Growth::Total { hit_points: 24, force_points: 8 });
        assert_eq!(sheet.feats, [FeatId(4), FeatId(1)], "nobody has a feat twice");
        assert_eq!([Skill::ComputerUse, Skill::Stealth].map(|skill| sheet.skills.get(skill)), [3, 5]);
    }

    #[test]
    fn the_player_remembers_the_dice_of_each_level() {
        let level = |hit_die, force_die| CreatureLevel {
            hit_die,
            force_die,
            ..CreatureLevel::read(&Struct::new(0), CodePage::Western)
        };
        let levels = vec![level(10, 0), level(6, 8), level(9, 9)];
        let player = Utc { is_player: true, levels, ..template(vec![class(3, 2, &[])]) };
        let sheet = rules().read_sheet(&player).expect("a player");
        let dice = |hit_die, force_die| LevelDice { hit_die, force_die };
        assert_eq!(sheet.growth, Growth::Levels(vec![dice(10, 0), dice(6, 8)]), "one for each level");
    }

    #[test]
    fn a_creature_needs_a_race_and_different_classes() {
        let rules = rules();
        let error = |from: &Utc| rules.read_sheet(from).expect_err("no creature");
        assert_eq!(error(&template(vec![])), SheetError::NoClass);
        assert_eq!(error(&template(vec![class(77, 1, &[])])), SheetError::UnknownClass(77));
        assert_eq!(error(&template(vec![class(1, 1, &[]), class(1, 1, &[])])), SheetError::SameClassTwice(ClassId(1)));
        let alien = |race| Utc { race, ..template(vec![class(0, 1, &[])]) };
        assert_eq!(error(&alien(7)), SheetError::UnknownRace(7));
        assert_eq!(rules.read_sheet(&alien(2)).map(|sheet| sheet.race), Ok(Race(2)), "an empty row will do");
    }

    #[test]
    fn an_item_keeps_the_properties_that_do_something() {
        let property = |property, upgrade| objects::ItemProperty {
            property,
            subtype: 8,
            cost_value: 1,
            upgrade,
            ..objects::ItemProperty::read(&Struct::new(0), CodePage::Western)
        };
        let from = Uti {
            base_item: 4,
            upgrades: 32,
            properties: vec![property(28, None), property(17, Some(5)), property(41, None)],
            ..Uti::read(&Struct::new(0), CodePage::Western)
        };
        let item = rules().read_item(ItemKey(7), &from);
        assert_eq!((item.key, item.base, item.upgrades), (ItemKey(7), BaseItemId(4), 32));
        let resistance = Property::DamageResistance { types: DamageTypes::FIRE, amount: 5 };
        let read = item.properties.iter().map(|entry| (entry.property, entry.upgrade)).collect::<Vec<_>>();
        assert_eq!(read, [(Property::Keen, None), (resistance, Some(5))]);
    }
}
