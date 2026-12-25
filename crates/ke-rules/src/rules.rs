use crate::base_item::{BaseItem, read_base_items};
use crate::class::{Class, SharedTables, read_classes};
use crate::encounter::EncounterRules;
use crate::experience::Rewards;
use crate::feat::{Feat, read_feats};
use crate::power::{ForceCosts, Power, read_powers, recommended_power};
use crate::profile::Profile;
use crate::property::{Property, PropertyTables, RawProperty};
use crate::recovery::Recovery;
use crate::scaling::{Balance, read_balances};
use crate::shield::{EnergyShield, read_shields};
use crate::skill::{SkillRule, read_skills};
use crate::table::{Source, Table, TableError};
use crate::{Abilities, Ability, AlignmentGroup, BaseItemId, ClassId, DamageBonus, FeatId, PowerId, Race, Skill};
use ke_formats::{Game, TwoDa};

/// The rules of one game, read from its tables.
#[derive(Clone, Debug)]
pub struct Rules {
    pub(crate) profile: &'static Profile,
    classes: Vec<Class>,
    feats: Vec<Option<Feat>>,
    skills: [SkillRule; Skill::ALL.len()],
    powers: Vec<Power>,
    base_items: Vec<BaseItem>,
    properties: PropertyTables,
    /// What each race adds to the scores.
    race_adjustments: Vec<Abilities<i32>>,
    force_costs: ForceCosts,
    /// The experience for the level after each one, from level 0.
    experience: Vec<u32>,
    pub(crate) rewards: Rewards,
    pub(crate) recovery: Recovery,
    /// The rows of `autobalance.2da`, which only K2 has.
    pub(crate) balances: Vec<Balance>,
    pub(crate) shields: Vec<EnergyShield>,
    encounters: EncounterRules,
}

impl Rules {
    /// Reads the tables that `find` gives by their names. The names are in lower case and have no extension.
    ///
    /// # Errors
    ///
    /// Fails when a table or a column is missing, or when a cell holds something that makes no sense there.
    pub fn load(game: Game, find: impl FnMut(&str) -> Option<TwoDa>) -> Result<Self, TableError> {
        let mut source = Source::new(find);
        let feat_table = source.table("feat")?;
        let skill_table = source.table("skills")?;
        let feat_gains = source.table("featgain")?;
        let power_gains = source.table("classpowergain")?;
        let defence = source.table("acbonus")?;
        let feats = read_feats(&feat_table)?;
        let shared = SharedTables {
            feats: &feat_table,
            skills: &skill_table,
            feat_gains: &feat_gains,
            power_gains: &power_gains,
            defence: &defence,
        };
        let classes = read_classes(&mut source, &shared, |row| feats.get(row).is_some_and(Option::is_some))?;
        let levels = (0..classes.len()).map(|class| power_level_column(game, class)).collect::<Vec<_>>();
        let race_adjustments = read_race_adjustments(&source.table("racialtypes")?)?;
        let experience = source.table("exptable")?;
        let experience = {
            let column = experience.column("xp")?;
            // The last row is the largest number there is, so that nobody gets further.
            (0..experience.rows()).map(|row| column.int(row) as u32).collect()
        };
        Ok(Self {
            profile: Profile::of(game),
            skills: read_skills(&skill_table)?,
            powers: read_powers(&source.table("spells")?, &levels)?,
            base_items: read_base_items(&source.table("baseitems")?)?,
            properties: PropertyTables::read(&mut source, race_adjustments.len())?,
            race_adjustments,
            force_costs: ForceCosts::read(&source.table("forceadjust")?)?,
            rewards: Rewards::read(game, &mut source)?,
            recovery: Recovery::read(game, &mut source)?,
            balances: read_balances(&mut source)?,
            shields: read_shields(&mut source)?,
            encounters: EncounterRules::read(&mut source)?,
            classes,
            feats,
            experience,
        })
    }

    /// The class with this number.
    pub fn class(&self, class: ClassId) -> Option<&Class> {
        self.classes.get(usize::from(class.0))
    }

    /// The feat with this number.
    pub fn feat(&self, feat: FeatId) -> Option<&Feat> {
        self.feats.get(usize::from(feat.0))?.as_ref()
    }

    /// All feats, by number.
    pub fn feats(&self) -> impl Iterator<Item = (FeatId, &Feat)> {
        self.feats.iter().enumerate().filter_map(|(row, feat)| Some((FeatId(row as u16), feat.as_ref()?)))
    }

    /// How many rows the table of feats has.
    pub(crate) fn feat_count(&self) -> u16 {
        self.feats.len() as u16
    }

    /// What a skill is about.
    pub fn skill(&self, skill: Skill) -> &SkillRule {
        &self.skills[skill as usize]
    }

    /// The power with this number.
    pub fn power(&self, power: PowerId) -> Option<&Power> {
        self.powers.get(usize::from(power.0))
    }

    /// All powers and other rows of their table, by number.
    pub fn powers(&self) -> impl Iterator<Item = (PowerId, &Power)> {
        self.powers.iter().enumerate().map(|(row, power)| (PowerId(row as u16), power))
    }

    /// How many rows the table of powers has.
    pub(crate) fn power_count(&self) -> u16 {
        self.powers.len() as u16
    }

    /// The kind of item with this number.
    pub fn base_item(&self, item: BaseItemId) -> Option<&BaseItem> {
        self.base_items.get(usize::from(item.0))
    }

    /// What a property of an item does. `None` when the game does nothing with it.
    pub fn property(&self, property: &RawProperty) -> Option<Property> {
        self.properties.property(property)
    }

    /// The extra damage of a row of `iprp_damagecost.2da`, which is the number that scripts give.
    pub fn damage_bonus(&self, row: i32) -> DamageBonus {
        self.properties.damage_bonus(row)
    }

    /// The race with this number, unless its row is missing.
    pub(crate) fn race(&self, number: u8) -> Option<Race> {
        (usize::from(number) < self.race_adjustments.len()).then_some(Race(number))
    }

    /// What `race` adds to the score of `ability`. Nothing in both games.
    pub fn race_adjustment(&self, race: Race, ability: Ability) -> i32 {
        self.race_adjustments.get(usize::from(race.0)).map_or(0, |scores| scores[ability])
    }

    /// How alignment changes the cost of Force powers.
    pub fn force_costs(&self) -> &ForceCosts {
        &self.force_costs
    }

    /// The power recommended at `place`, from 1, to someone whose alignment is in `group`.
    pub fn recommended_power(&self, group: AlignmentGroup, place: u16) -> Option<PowerId> {
        recommended_power(&self.powers, group, place)
    }

    /// How encounters choose their creatures.
    pub fn encounters(&self) -> &EncounterRules {
        &self.encounters
    }

    /// The highest character level: 20 in K1, 50 in K2.
    pub fn max_level(&self) -> u8 {
        self.experience.len().saturating_sub(1).try_into().unwrap_or(u8::MAX)
    }

    /// The experience with which a character of `level` can go up to the next one. K1 0x005a6810.
    pub fn experience_after(&self, level: u8) -> u32 {
        self.experience.get(usize::from(level)).copied().unwrap_or(u32::MAX)
    }
}

/// K1 0x0054fec0.
fn read_race_adjustments(table: &Table) -> Result<Vec<Abilities<i32>>, TableError> {
    let columns = ["stradjust", "dexadjust", "conadjust", "intadjust", "wisadjust", "chaadjust"];
    let mut races = vec![Abilities::default(); table.rows()];
    for (ability, column) in Ability::ALL.into_iter().zip(columns) {
        let column = table.column(column)?;
        for (row, scores) in races.iter_mut().enumerate() {
            scores[ability] = column.int(row);
        }
    }
    Ok(races)
}

/// The column of `spells.2da` that says from which level a class can learn a power. K1 0x0059b650.
fn power_level_column(game: Game, class: usize) -> Option<&'static str> {
    match (game, class) {
        (_, 0..=2) => None,
        (_, 3) => Some("guardian"),
        (_, 4) => Some("consular"),
        (_, 5) => Some("sentinel"),
        (Game::K2, 11) => Some("weapmstr"),
        (Game::K2, 12) => Some("jedimaster"),
        (Game::K2, 13) => Some("watchman"),
        (Game::K2, 14) => Some("marauder"),
        (Game::K2, 15) => Some("sithlord"),
        (Game::K2, 16) => Some("assassin"),
        _ => Some("inate"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class::{FeatGain, FeatOffer};
    use crate::testing::{rules, table_text};
    use crate::{Ability, Alignment, DamageTypes, DefencePart, Save, Side, Wield};

    #[test]
    fn a_class_gathers_what_all_tables_say_about_it() {
        let rules = rules();
        let fighter = rules.class(ClassId(0)).expect("class 0");
        assert_eq!((fighter.hit_die, fighter.force_die, fighter.uses_force), (10, 0, false));
        assert_eq!(fighter.primary_ability, Ability::Strength);
        assert_eq!(fighter.recommended_abilities[Ability::Wisdom], 12);
        assert_eq!([0, 1, 3, 4].map(|level| fighter.attack_bonus(level)), [0, 1, 3, 0]);
        assert_eq!([Save::Fortitude, Save::Reflex, Save::Will].map(|save| fighter.save_bonus(save, 2)), [3, 0, 1]);
        assert_eq!(fighter.defence_bonus(2), 0);
        assert_eq!(fighter.feat_gain(1), FeatGain { normal: 1, bonus: 0 });
        let mystic = rules.class(ClassId(3)).expect("class 3");
        assert_eq!([1, 2].map(|level| mystic.power_gain(level)), [2, 1]);
        assert_eq!([0, 1, 3].map(|level| mystic.defence_bonus(level)), [2, 2, 4], "row 0 is for level 0");
        assert_eq!(rules.class(ClassId(9)).map(|class| class.hit_die), None);
    }

    #[test]
    fn a_class_has_its_own_list_of_feats() {
        let rules = rules();
        let fighter = rules.class(ClassId(0)).expect("class 0");
        assert_eq!(fighter.granted_feats(1).collect::<Vec<_>>(), [FeatId(1)]);
        assert_eq!(fighter.granted_feats(2).count(), 0);
        assert_eq!(fighter.feat(FeatId(2)).map(|feat| feat.offer), Some(FeatOffer::NormalOrBonus));
        assert_eq!(fighter.feat(FeatId(4)), None, "not for this class");
        assert!(rules.feat(FeatId(0)).is_none() && fighter.feat(FeatId(0)).is_none(), "a row without a name");
        assert_eq!(fighter.recommended_feat(1), Some(FeatId(3)));
        assert_eq!(fighter.recommended_feat(2), Some(FeatId(2)), "the last of two without a place");
        let mystic = rules.class(ClassId(3)).expect("class 3");
        assert_eq!(mystic.recommended_feat(2), Some(FeatId(4)), "the third without a place");
    }

    #[test]
    fn a_skill_without_a_place_is_never_recommended() {
        let rules = rules();
        let fighter = rules.class(ClassId(0)).expect("class 0");
        assert_eq!(fighter.recommended_skill(1), Some(Skill::TreatInjury));
        assert_eq!(fighter.recommended_skill(8), None);
        let mystic = rules.class(ClassId(3)).expect("class 3");
        assert_eq!(
            mystic.recommended_skill(1),
            Some(Skill::Stealth),
            "0 is no place, and the second such skill stands in"
        );
        assert!(fighter.skill(Skill::Demolitions).class_skill && !fighter.skill(Skill::Stealth).class_skill);
    }

    #[test]
    fn feats_name_what_they_need() {
        let rules = rules();
        let feat = rules.feat(FeatId(3)).expect("feat 3");
        assert_eq!((feat.min_level, feat.prerequisites.as_slice()), (4, [FeatId(1), FeatId(2)].as_slice()));
        assert_eq!(feat.min_abilities[Ability::Dexterity], 13);
        assert_eq!((feat.alternatives.as_slice(), feat.skill), ([FeatId(4)].as_slice(), Some(Skill::ComputerUse)));
        assert_eq!(rules.feat(FeatId(1)).and_then(|feat| feat.successor), Some(FeatId(2)));
    }

    #[test]
    fn alignment_makes_powers_cheap_or_dear() {
        let rules = rules();
        let light = rules.power(PowerId(1)).expect("power 1");
        assert_eq!((light.side, light.cost), (Some(Side::Light), 10));
        let cost = |alignment| light.cost_for(Alignment::new(alignment), rules.force_costs());
        assert_eq!([cost(0), cost(50), cost(100)], [17, 10, 5]);
        assert_eq!(cost(60), 8, "nine tenths of 10 come out below 9");
        let plain = rules.power(PowerId(3)).expect("power 3");
        assert_eq!(plain.cost_for(Alignment::new(0), rules.force_costs()), 15);
    }

    #[test]
    fn powers_are_learned_in_order_and_from_a_level() {
        let rules = rules();
        let power = rules.power(PowerId(2)).expect("power 2");
        assert_eq!(power.prerequisites, [PowerId(1), PowerId(3)]);
        assert_eq!([0, 3].map(|class| power.min_level(ClassId(class))), [None, Some(6)]);
        let stance = rules.power(PowerId(4)).expect("power 4");
        assert_eq!(stance.min_level(ClassId(3)), None, "-1 is no level");
        let recommended = |group, place| rules.recommended_power(group, place);
        assert_eq!(recommended(AlignmentGroup::Light, 1), Some(PowerId(2)));
        assert_eq!(recommended(AlignmentGroup::Neutral, 2), Some(PowerId(1)), "the light side's order");
        assert_eq!(recommended(AlignmentGroup::Dark, 5), Some(PowerId(3)));
        assert_eq!(recommended(AlignmentGroup::Dark, 1), Some(PowerId(1)), "the first without a place, not the second");
        assert_eq!(recommended(AlignmentGroup::Light, 8), Some(PowerId(3)), "row 0 is no power to learn");
    }

    #[test]
    fn only_armor_limits_dexterity() {
        let rules = rules();
        let item = |row| rules.base_item(BaseItemId(row)).expect("a kind of item");
        assert_eq!((item(1).defence, item(1).max_dexterity), (5, Some(3)));
        assert_eq!((item(2).defence, item(2).max_dexterity), (4, None), "a droid's plating");
        assert_eq!((item(3).defence, item(3).max_dexterity), (0, None), "a robe");
        assert_eq!(item(1).defence_part, DefencePart::Dodge);
    }

    #[test]
    fn a_weapon_without_a_kind_of_damage_does_universal_damage() {
        let rules = rules();
        let sword = rules.base_item(BaseItemId(0)).expect("a kind of item");
        assert_eq!((sword.wield, sword.damage), (Some(Wield::OneHanded), DamageTypes::SLASHING));
        assert_eq!((sword.focus_feat, sword.required_feats.as_slice()), (Some(FeatId(2)), [FeatId(1)].as_slice()));
        assert_eq!(rules.base_item(BaseItemId(1)).map(|item| item.damage), Some(DamageTypes::UNIVERSAL));
    }

    #[test]
    fn the_experience_table_ends_the_climb() {
        let rules = rules();
        assert_eq!(rules.max_level(), 8);
        assert_eq!([0, 1, 2, 8, 9].map(|level| rules.experience_after(level)), [0, 1000, 3000, u32::MAX, u32::MAX]);
    }

    #[test]
    fn a_mistake_in_a_table_is_named() {
        let load = |name: &'static str, from: &'static str, to: &'static str| {
            Rules::load(Game::K1, move |table| {
                let text = table_text(table)?;
                Some(crate::testing::table(&if table == name { text.replace(from, to) } else { text.into() }))
            })
            .map(drop)
            .map_err(|error| error.to_string())
        };
        assert_eq!(
            load("classes", "STR", "LCK"),
            Err("classes.2da: row 0, column primaryabil: \"LCK\" is no ability".into())
        );
        assert_eq!(load("classes", "atk_full", "atk_gone"), Err("atk_gone.2da: there is no such table".into()));
        assert_eq!(load("feat", "fig_list", "fig_lost"), Err("feat.2da: the column fig_list is missing".into()));
        assert_eq!(load("none", "", ""), Ok(()));
    }
}
