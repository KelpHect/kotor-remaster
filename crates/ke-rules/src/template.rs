use std::error::Error;
use std::fmt;

use crate::{
    Abilities, Alignment, BaseItemId, ClassId, ClassLevels, FeatId, Growth, Item, ItemKey, ItemProperty, LevelDice,
    PowerId, RawProperty, Rules, SaveBonuses, Sheet, Skill, SkillRanks, Slot,
};
use ke_formats::ResRef;
use ke_formats::gff::Struct;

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
    /// The sheet in the template of a creature, or in a creature of a saved game. K1 0x005afce0 and 0x005aeb30.
    ///
    /// # Errors
    ///
    /// Fails when the race or a class makes no sense.
    pub fn read_sheet(&self, from: &Struct) -> Result<Sheet, SheetError> {
        let byte = |label: &str| from.u8(label).unwrap_or(0);
        let race = byte("Race");
        let race = self.race(race).ok_or(SheetError::UnknownRace(race))?;
        let mut classes: Vec<ClassLevels> = Vec::new();
        // The original has room for two, and an entry without a class ends the list.
        for entry in from.list("ClassList").iter().take(2) {
            let Some(number) = entry.i32("Class").filter(|number| *number != -1) else { break };
            let class = u8::try_from(number).ok().map(ClassId).filter(|class| self.class(*class).is_some());
            let class = class.ok_or(SheetError::UnknownClass(number))?;
            if classes.iter().any(|other| other.class == class) {
                return Err(SheetError::SameClassTwice(class));
            }
            let powers = entry.list("KnownList0").iter().filter_map(|power| power.u16("Spell").map(PowerId));
            let level = entry.i16("ClassLevel").unwrap_or(0) as u8;
            classes.push(ClassLevels { class, level, drained: 0, powers: powers.collect() });
        }
        if classes.is_empty() {
            return Err(SheetError::NoClass);
        }
        let abilities = ["Str", "Dex", "Con", "Int", "Wis", "Cha"].map(|label| from.u8(label).unwrap_or(10));
        let bonus = |label: &str| from.i16(label).unwrap_or(0) as i8;
        let mut skills = SkillRanks::default();
        for (skill, entry) in Skill::ALL.into_iter().zip(from.list("SkillList")) {
            skills.set(skill, entry.u8("Rank").unwrap_or(0) as i8);
        }
        let growth = if byte("IsPC") != 0 {
            let level = classes.iter().map(|entry| usize::from(entry.level)).sum::<usize>();
            let dice = |entry: &Struct| LevelDice {
                hit_die: entry.u8("LvlStatHitDie").unwrap_or(0),
                force_die: entry.u8("LvlStatForce").unwrap_or(0),
            };
            Growth::Levels(from.list("LvlStatList").iter().take(level).map(dice).collect())
        } else {
            let points = |label: &str| from.i16(label).unwrap_or(0).into();
            Growth::Total { hit_points: points("HitPoints"), force_points: points("ForcePoints") }
        };
        let mut sheet = Sheet {
            race,
            subrace: byte("SubraceIndex"),
            abilities: Abilities::new(abilities),
            classes,
            feats: Vec::new(),
            skills,
            skill_points: from.u16("SkillPoints").unwrap_or(0),
            alignment: Alignment::new(from.u8("GoodEvil").unwrap_or(50).into()),
            experience: from.u32("Experience").unwrap_or(0),
            natural_defence: byte("NaturalAC"),
            save_bonuses: SaveBonuses {
                fortitude: bonus("fortbonus"),
                reflex: bonus("refbonus"),
                will: bonus("willbonus"),
            },
            growth,
        };
        from.list("FeatList").iter().filter_map(|entry| entry.u16("Feat")).for_each(|feat| sheet.learn(FeatId(feat)));
        Ok(sheet)
    }

    /// An item from its template or from a saved game. K1 0x0055fcd0.
    pub fn read_item(&self, key: ItemKey, from: &Struct) -> Item {
        let property = |entry: &Struct| {
            let raw = RawProperty {
                name: entry.u16("PropertyName")?,
                subtype: entry.u16("Subtype").unwrap_or(0),
                cost_table: entry.u8("CostTable").unwrap_or(0),
                cost_value: entry.u16("CostValue").unwrap_or(0),
                param1_value: entry.u8("Param1Value").unwrap_or(0),
            };
            let upgrade = entry.u8("UpgradeType").filter(|row| *row != u8::MAX);
            Some(ItemProperty { property: self.property(&raw)?, upgrade })
        };
        Item {
            key,
            base: BaseItemId(from.i32("BaseItem").and_then(|base| base.try_into().ok()).unwrap_or(u16::MAX)),
            properties: from.list("PropertiesList").iter().filter_map(property).collect(),
            upgrades: from.u32("Upgrades").unwrap_or(0),
        }
    }
}

/// The places and templates of what a creature wears, in the order in which it puts them on. What it can't wear goes into
/// its inventory. K1 0x004ffda0.
pub fn worn_templates(from: &Struct) -> impl Iterator<Item = (Slot, ResRef)> {
    from.list("Equip_ItemList")
        .iter()
        .filter_map(|entry| Some((Slot::from_mask(entry.id)?, entry.resref("EquippedRes")?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rules;
    use crate::{Ability, DamageTypes, Property, Race};
    use ke_formats::gff::Value;

    fn structure<const N: usize>(fields: [(&str, Value); N]) -> Struct {
        let mut structure = Struct::new(0);
        fields.into_iter().for_each(|(label, value)| structure.set(label, value));
        structure
    }

    fn class(number: i32, level: i16, powers: &[u16]) -> Struct {
        let powers = powers.iter().map(|power| structure([("Spell", Value::U16(*power))])).collect();
        structure([
            ("Class", Value::I32(number)),
            ("ClassLevel", Value::I16(level)),
            ("KnownList0", Value::List(powers)),
        ])
    }

    fn template(classes: Vec<Struct>) -> Struct {
        structure([
            ("Race", Value::U8(6)),
            ("ClassList", Value::List(classes)),
            ("Wis", Value::U8(15)),
            ("GoodEvil", Value::U8(200)),
            ("HitPoints", Value::I16(24)),
            ("ForcePoints", Value::I16(8)),
            ("refbonus", Value::I16(-2)),
            ("FeatList", Value::List([4, 1, 4].map(|feat| structure([("Feat", Value::U16(feat))])).to_vec())),
            ("SkillList", Value::List([3, 0, 5].map(|rank| structure([("Rank", Value::U8(rank))])).to_vec())),
        ])
    }

    #[test]
    fn a_template_has_what_is_stored_of_a_creature() {
        let sheet = rules().read_sheet(&template(vec![class(3, 4, &[1, 3]), class(0, 2, &[])])).expect("a creature");
        assert_eq!((sheet.level(), sheet.classes[0].powers.len()), (6, 2));
        assert_eq!((sheet.abilities[Ability::Wisdom], sheet.abilities[Ability::Strength]), (15, 10));
        assert_eq!((sheet.alignment.value(), sheet.save_bonuses.reflex), (100, -2));
        assert_eq!(sheet.growth, Growth::Total { hit_points: 24, force_points: 8 });
        assert_eq!(sheet.feats, [FeatId(4), FeatId(1)], "nobody has a feat twice");
        assert_eq!([Skill::ComputerUse, Skill::Stealth].map(|skill| sheet.skills.get(skill)), [3, 5]);
    }

    #[test]
    fn the_player_remembers_the_dice_of_each_level() {
        let mut player = template(vec![class(3, 2, &[])]);
        player.set("IsPC", Value::U8(1));
        let level =
            |hit_die, force| structure([("LvlStatHitDie", Value::U8(hit_die)), ("LvlStatForce", Value::U8(force))]);
        player.set("LvlStatList", Value::List(vec![level(10, 0), level(6, 8), level(9, 9)]));
        let sheet = rules().read_sheet(&player).expect("a player");
        let dice = |hit_die, force_die| LevelDice { hit_die, force_die };
        assert_eq!(sheet.growth, Growth::Levels(vec![dice(10, 0), dice(6, 8)]), "one for each level");
    }

    #[test]
    fn a_creature_needs_a_race_and_different_classes() {
        let rules = rules();
        let error = |from: &Struct| rules.read_sheet(from).expect_err("no creature");
        assert_eq!(error(&template(vec![])), SheetError::NoClass);
        assert_eq!(error(&template(vec![class(77, 1, &[])])), SheetError::UnknownClass(77));
        assert_eq!(error(&template(vec![class(1, 1, &[]), class(1, 1, &[])])), SheetError::SameClassTwice(ClassId(1)));
        let mut alien = template(vec![class(0, 1, &[])]);
        alien.set("Race", Value::U8(7));
        assert_eq!(error(&alien), SheetError::UnknownRace(7));
        alien.set("Race", Value::U8(2));
        assert_eq!(rules.read_sheet(&alien).map(|sheet| sheet.race), Ok(Race(2)), "an empty row will do");
        let one = rules.read_sheet(&template(vec![class(0, 1, &[]), class(-1, 9, &[])]));
        assert_eq!(one.map(|sheet| sheet.level()), Ok(1), "-1 is no class");
        let three = [0, 1, 2].map(|number| class(number, 1, &[])).to_vec();
        assert_eq!(rules.read_sheet(&template(three)).map(|sheet| sheet.level()), Ok(2), "there is room for two");
    }

    #[test]
    fn an_item_keeps_the_properties_that_do_something() {
        let property = |name, upgrade: Option<u8>| {
            let mut entry = structure([
                ("PropertyName", Value::U16(name)),
                ("Subtype", Value::U16(8)),
                ("CostValue", Value::U16(1)),
            ]);
            upgrade.into_iter().for_each(|row| entry.set("UpgradeType", Value::U8(row)));
            entry
        };
        let list = vec![property(28, None), property(17, Some(5)), property(41, None), property(28, Some(255))];
        let from = structure([
            ("BaseItem", Value::I32(4)),
            ("Upgrades", Value::U32(32)),
            ("PropertiesList", Value::List(list)),
        ]);
        let item = rules().read_item(ItemKey(7), &from);
        assert_eq!((item.key, item.base, item.upgrades), (ItemKey(7), BaseItemId(4), 32));
        let resistance = Property::DamageResistance { types: DamageTypes::FIRE, amount: 5 };
        let expected = [(Property::Keen, None), (resistance, Some(5)), (Property::Keen, None)];
        let read = item.properties.iter().map(|entry| (entry.property, entry.upgrade)).collect::<Vec<_>>();
        assert_eq!(read, expected);
    }

    #[test]
    fn what_a_creature_wears_has_its_place_in_the_number_of_the_entry() {
        let worn = |mask, name: &str| {
            let mut entry = structure([("EquippedRes", Value::ResRef(name.into()))]);
            entry.id = mask;
            entry
        };
        let list = vec![worn(16, "sword"), worn(2, "robe"), worn(3, "nowhere")];
        let from = structure([("Equip_ItemList", Value::List(list))]);
        let places = worn_templates(&from).map(|(slot, name)| (slot, name.to_string())).collect::<Vec<_>>();
        assert_eq!(places, [(Slot::RightWeapon, "sword".into()), (Slot::Body, "robe".into())]);
    }
}
