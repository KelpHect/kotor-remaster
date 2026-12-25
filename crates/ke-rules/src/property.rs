use crate::table::{Source, Table, TableError};
use crate::{
    Ability, AlignmentGroup, ClassId, DamageBonus, DamageTypes, DefencePart, FeatId, Immunity, PowerId, Race, Save,
    Skill, Versus,
};
use ke_formats::TwoDa;
use ke_reflect::Reflect;

/// A property of an item in the numbers of its template.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct RawProperty {
    /// A row of `itempropdef.2da`.
    pub name: u16,
    /// What it is about: an ability, a skill, a power and so on, depending on the property.
    pub subtype: u16,
    /// A row of `iprp_costtable.2da`.
    pub cost_table: u8,
    /// A row of that table, or for some properties the number itself.
    pub cost_value: u16,
    /// A second number, which few properties have.
    pub param1_value: u8,
}

/// What a property of an item does, with the amounts looked up in the tables.
///
/// A property that the games have but do nothing with is none, such as the penalty to hit of row 41.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Property {
    Ability {
        ability: Ability,
        amount: i32,
    },
    AbilityPenalty {
        ability: Ability,
        amount: i32,
    },
    Defence {
        amount: i32,
        versus: Versus,
        against: Option<DamageTypes>,
    },
    DefencePenalty {
        part: DefencePart,
        amount: i32,
    },
    /// Adds to attack rolls and to damage.
    Enhancement {
        amount: i32,
        /// `amount` as a row of `iprp_damagecost.2da`, which is how the original adds it to the damage.
        damage: DamageBonus,
        versus: Versus,
    },
    Attack {
        amount: i32,
        versus: Versus,
    },
    AttackPenalty {
        amount: i32,
    },
    Damage {
        bonus: DamageBonus,
        types: DamageTypes,
        versus: Versus,
    },
    /// Takes from the damage. The amount is a row of `iprp_damagecost.2da` too.
    DamagePenalty {
        bonus: DamageBonus,
    },
    DamageImmunity {
        types: DamageTypes,
        percent: i32,
    },
    DamageVulnerability {
        types: DamageTypes,
        percent: i32,
    },
    /// Takes `amount` from the damage of attacks whose bonus is below `power`.
    DamageReduction {
        amount: i32,
        power: i32,
    },
    DamageResistance {
        types: DamageTypes,
        amount: i32,
    },
    BonusFeat(FeatId),
    Power {
        power: PowerId,
        uses: Uses,
    },
    Save {
        save: Option<Save>,
        amount: i32,
    },
    SavePenalty {
        save: Option<Save>,
        amount: i32,
    },
    Skill {
        skill: Skill,
        amount: i32,
    },
    SkillPenalty {
        skill: Skill,
        amount: i32,
    },
    Immunity(Immunity),
    /// Immunity against the loss of levels and of ability scores.
    DrainImmunity,
    FreedomOfMovement,
    ForceResistance(i32),
    /// Hit points every six seconds.
    Regeneration(i32),
    /// Force points every six seconds.
    ForceRegeneration(i32),
    BoltDeflection(i32),
    BoltDeflectionPenalty(i32),
    TrueSeeing,
    /// Gives the wearer this row of `appearance.2da`.
    Disguise(u16),
    /// Doubles the numbers that threaten a critical hit.
    Keen,
    /// Lets strength add to the damage of a ranged weapon, up to this much.
    Mighty(i32),
    /// The weapon's own dice do nothing.
    NoDamage,
    OnHit(OnHit),
    /// More damage on a critical hit.
    MassiveCritical(DamageBonus),
    /// K2: its wearer's steps make no sound.
    SilentSteps,
    /// K2: a hit destroys a door or a container at once.
    CutsDoors,
    /// K2: better at sniper shots.
    SniperUpgrade,
    /// K2: better at rapid shots.
    RapidShotUpgrade,
    /// K2: leaves its wearer more dexterity.
    MoreDexterity(i32),
    /// The dice of a creature's own weapon.
    CreatureDamage {
        dice: u8,
        die: u8,
    },
    /// Only this group can wear it.
    LimitAlignment(AlignmentGroup),
    /// Only the classes named by such properties can wear it.
    LimitClass(ClassId),
    /// Only the races named by such properties can wear it.
    LimitRace(Race),
    /// Only someone with the feat can wear it.
    LimitFeat(FeatId),
    /// K2: only this gender can wear it, by the row of `gender.2da`.
    LimitGender(u8),
    /// K2: only the subraces and races named by such properties can wear it.
    LimitSubrace(u8),
    /// K2: only those named by such properties can wear it, by the row of `iprp_pc.2da`. Row 0 is the player.
    LimitPerson(u16),
    /// K2: only someone whose ability has this score can wear it.
    LimitAbility {
        ability: Ability,
        score: i32,
    },
}

/// How often the power of an item can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Uses {
    /// Once, then the item is gone.
    Once,
    /// As long as there are that many charges for each use.
    Charges(u8),
    PerDay(u8),
    /// Again after that many minutes.
    Minutes(u8),
    Unlimited,
}

/// What a weapon does to a target it hits, besides damage. K1 0x005bafa0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OnHit {
    pub kind: OnHitKind,
    /// What the target has to reach with its saving throw.
    pub difficulty: i32,
    /// The chance in percent. The kinds without a duration have their own.
    pub chance: i32,
    pub rounds: i32,
    /// What it means depends on the kind: an ability, a poison or a race.
    pub parameter: u8,
}

/// The kinds of such effects, by their row in `iprp_onhit.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnHitKind {
    Sleep,
    Stun,
    Paralysis,
    Confusion,
    Fear,
    Slow,
    AbilityDamage,
    Poison,
    SlayRace,
    SlayAlignment,
    Death,
    /// Only K2 has it.
    Knockdown,
}

/// The tables behind the properties of items.
#[derive(Clone, Debug)]
pub(crate) struct PropertyTables {
    /// By the rows of `iprp_costtable.2da`. The games name some tables that they don't have.
    costs: Vec<Option<Vec<i32>>>,
    damage: Vec<DamageBonus>,
    creature_damage: Vec<(u8, u8)>,
    /// Chance and rounds.
    on_hit_durations: Vec<(i32, i32)>,
    /// Which kinds of on-hit effects take a duration from their parameter.
    on_hit_has_duration: Vec<bool>,
    /// How many races there are. This number stands for all of them.
    races: usize,
}

impl PropertyTables {
    pub fn read<F: FnMut(&str) -> Option<TwoDa>>(source: &mut Source<F>, races: usize) -> Result<Self, TableError> {
        let index = source.table("iprp_costtable")?;
        let names = index.column("name")?;
        let mut costs = Vec::with_capacity(index.rows());
        for row in 0..index.rows() {
            let table = names.text(row).and_then(|name| source.table(name).ok());
            costs.push(table.map(|table| amounts(&table)));
        }
        let damage = source.table("iprp_damagecost")?;
        let [dice, die, rank] = [damage.column("numdice")?, damage.column("die")?, damage.column("rank")?];
        let damage = (0..damage.rows())
            .map(|row| {
                let number = row as i32;
                Ok(DamageBonus::new(number, dice.number(row)?, die.number(row)?, rank.int(row)))
            })
            .collect::<Result<_, _>>()?;
        let creature = source.table("iprp_monstcost")?;
        let [dice, die] = [creature.column("numdice")?, creature.column("die")?];
        let creature_damage =
            (0..creature.rows()).map(|row| Ok((dice.number(row)?, die.number(row)?))).collect::<Result<_, _>>()?;
        let durations = source.table("iprp_onhitdur")?;
        let [chance, rounds] = [durations.column("effectchance")?, durations.column("durationrounds")?];
        let on_hit_durations = (0..durations.rows()).map(|row| (chance.int(row), rounds.int(row))).collect();
        let on_hit = source.table("iprp_onhit")?;
        let parameter = on_hit.column("param1resref")?;
        let on_hit_has_duration = (0..on_hit.rows()).map(|row| parameter.find(row) == Some(1)).collect();
        Ok(Self { costs, damage, creature_damage, on_hit_durations, on_hit_has_duration, races })
    }

    /// A row of `iprp_damagecost.2da`. A row that isn't there adds nothing.
    pub fn damage_bonus(&self, row: i32) -> DamageBonus {
        usize::try_from(row).ok().and_then(|row| self.damage.get(row)).copied().unwrap_or_default()
    }

    fn cost(&self, table: u8, row: u16) -> Option<i32> {
        self.costs.get(usize::from(table))?.as_ref()?.get(usize::from(row)).copied()
    }

    /// What a property does. K1 0x004ea9f0 has the list of the functions that apply them.
    pub fn property(&self, raw: &RawProperty) -> Option<Property> {
        let RawProperty { name, subtype, cost_table, cost_value, param1_value } = *raw;
        // Which table an amount comes from is fixed for most properties, whatever the template says.
        let amount = |table| self.cost(table, cost_value).unwrap_or(0);
        let penalty = |table| -self.cost(table, cost_value).unwrap_or(0);
        let raw_amount = i32::from(cost_value);
        let number = i32::from(subtype);
        let ability = || Ability::from_number(number);
        let skill = || Skill::from_number(number);
        let types = || DamageTypes::from_index(usize::from(subtype));
        let named_race = || u8::try_from(subtype).ok().map(Race);
        let race = || Versus { race: named_race().filter(|_| usize::from(subtype) != self.races), alignment: None };
        // The original puts neutral opponents in a place where nothing looks for them, so such a property counts against
        // everyone.
        let alignment = || Versus {
            race: None,
            alignment: AlignmentGroup::from_number(number).filter(|group| *group != AlignmentGroup::Neutral),
        };
        let everyone = Versus::default();
        let save = || match subtype {
            1 => Some(Save::Fortitude),
            2 => Some(Save::Reflex),
            3 => Some(Save::Will),
            _ => None,
        };
        let enhancement = |versus| {
            let amount = amount(cost_table);
            Property::Enhancement { amount, damage: self.damage_bonus(amount), versus }
        };
        let damage = |types: Option<DamageTypes>, versus| {
            Some(Property::Damage { bonus: self.damage_bonus(raw_amount), types: types?, versus })
        };
        let other_types = || DamageTypes::from_index(usize::from(param1_value));
        Some(match name {
            0 => Property::Ability { ability: ability()?, amount: amount(1) },
            1 => Property::Defence { amount: amount(1), versus: everyone, against: None },
            2 => {
                let alignment = AlignmentGroup::from_number(number);
                Property::Defence { amount: amount(1), versus: Versus { race: None, alignment }, against: None }
            }
            3 => {
                let against = Some(DamageTypes::from_bits(subtype));
                Property::Defence { amount: amount(1), versus: everyone, against }
            }
            4 => Property::Defence { amount: amount(1), versus: race(), against: None },
            5 => enhancement(everyone),
            6 => enhancement(alignment()),
            7 => enhancement(race()),
            8 => Property::AttackPenalty { amount: penalty(20) },
            9 => Property::BonusFeat(FeatId(subtype)),
            10 => Property::Power { power: PowerId(subtype), uses: uses(cost_value)? },
            11 => damage(types(), everyone)?,
            12 => damage(other_types(), alignment())?,
            13 => damage(other_types(), race())?,
            14 => Property::DamageImmunity { types: types()?, percent: amount(cost_table) },
            15 => Property::DamagePenalty { bonus: self.damage_bonus(penalty(20)) },
            16 => Property::DamageReduction { amount: amount(6), power: number + 1 },
            17 => Property::DamageResistance { types: types()?, amount: amount(7) },
            18 => Property::DamageVulnerability { types: types()?, percent: amount(22) },
            19 => Property::AbilityPenalty { ability: ability()?, amount: penalty(21) },
            20 => Property::DefencePenalty { part: DefencePart::from_number(number)?, amount: penalty(20) },
            21 => Property::SkillPenalty { skill: skill()?, amount: penalty(21) },
            24 => match subtype {
                0 => Property::Immunity(Immunity::SneakAttack),
                1 => Property::DrainImmunity,
                2 => Property::Immunity(Immunity::MindAffecting),
                3 => Property::Immunity(Immunity::Poison),
                4 => Property::Immunity(Immunity::Disease),
                5 => Property::Immunity(Immunity::Fear),
                6 => Property::Immunity(Immunity::Knockdown),
                7 => Property::Immunity(Immunity::Paralysis),
                8 => Property::Immunity(Immunity::CriticalHit),
                9 => Property::Immunity(Immunity::Death),
                _ => return None,
            },
            25 => Property::ForceResistance(amount(11)),
            // Row 26 names a danger, but the original reads it like row 27, as one of the three throws. K1 0x004e67d0.
            26 | 27 => signed_save(save(), amount(1)),
            33 | 34 => signed_save(save(), amount(20)),
            28 => Property::Keen,
            30 => Property::Mighty(raw_amount),
            31 => Property::NoDamage,
            32 => Property::OnHit(self.on_hit(raw)?),
            35 => Property::Regeneration(raw_amount),
            36 => Property::Skill { skill: skill()?, amount: raw_amount },
            38 => Property::Attack { amount: amount(cost_table), versus: everyone },
            39 => Property::Attack { amount: amount(cost_table), versus: alignment() },
            40 => Property::Attack { amount: amount(cost_table), versus: race() },
            43 => Property::LimitAlignment(AlignmentGroup::from_number(number)?),
            44 => Property::LimitClass(ClassId(subtype.try_into().ok()?)),
            45 => Property::LimitRace(named_race()?),
            47 => Property::TrueSeeing,
            49 => Property::MassiveCritical(self.damage_bonus(raw_amount)),
            50 => Property::FreedomOfMovement,
            51 => {
                let (dice, die) =
                    self.creature_damage.get(usize::from(cost_value)).copied().filter(|_| cost_value != 0)?;
                Property::CreatureDamage { dice, die }
            }
            54 => Property::ForceRegeneration(raw_amount),
            55 => Property::BoltDeflection(raw_amount),
            56 => Property::BoltDeflectionPenalty(raw_amount),
            57 => Property::LimitFeat(FeatId(subtype)),
            59 => Property::Disguise(subtype),
            60 => Property::LimitGender(subtype.try_into().ok()?),
            61 => Property::LimitSubrace(subtype.try_into().ok()?),
            62 => Property::LimitPerson(subtype),
            63 => Property::SilentSteps,
            64 => Property::CutsDoors,
            66 => Property::SniperUpgrade,
            67 => Property::RapidShotUpgrade,
            68 => Property::MoreDexterity(raw_amount),
            69 => Property::LimitAbility { ability: ability()?, score: amount(26) },
            _ => return None,
        })
    }

    /// K1 0x005bafa0.
    fn on_hit(&self, raw: &RawProperty) -> Option<OnHit> {
        let kind = match raw.subtype {
            0 => OnHitKind::Sleep,
            1 => OnHitKind::Stun,
            2 => OnHitKind::Paralysis,
            3 => OnHitKind::Confusion,
            4 => OnHitKind::Fear,
            5 => OnHitKind::Slow,
            6 => OnHitKind::AbilityDamage,
            7 => OnHitKind::Poison,
            8 => OnHitKind::SlayRace,
            9 => OnHitKind::SlayAlignment,
            10 => OnHitKind::Death,
            11 => OnHitKind::Knockdown,
            _ => return None,
        };
        let has_duration = self.on_hit_has_duration.get(usize::from(raw.subtype)).copied().unwrap_or(false);
        let duration = self.on_hit_durations.get(usize::from(raw.param1_value)).filter(|_| has_duration);
        // Without a duration four kinds always work, and slaying never does.
        let always =
            matches!(kind, OnHitKind::AbilityDamage | OnHitKind::Poison | OnHitKind::Death | OnHitKind::Knockdown);
        let (chance, rounds) = duration.copied().unwrap_or((if always { 100 } else { 0 }, 0));
        let difficulty = self.cost(25, raw.cost_value).unwrap_or(20);
        Some(OnHit { kind, difficulty, chance, rounds, parameter: raw.param1_value })
    }
}

/// A row of `iprp_chargecost.2da`. K1 0x00555a60 and 0x0055de20.
fn uses(row: u16) -> Option<Uses> {
    Some(match row {
        1 => Uses::Once,
        2..=6 => Uses::Charges(7 - row as u8),
        7 | 13 => Uses::Unlimited,
        8..=12 => Uses::PerDay(row as u8 - 7),
        14..=18 => Uses::Minutes(row as u8 - 13),
        _ => return None,
    })
}

/// A negative amount is a penalty, whichever of the two properties it belongs to. K1 0x004e67d0.
fn signed_save(save: Option<Save>, amount: i32) -> Property {
    if amount < 0 { Property::SavePenalty { save, amount: -amount } } else { Property::Save { save, amount } }
}

/// The amount in every row. Most tables call it a value, those of damage reduction and resistance an amount.
fn amounts(table: &Table) -> Vec<i32> {
    let column = table.column("value").or_else(|_| table.column("amount"));
    (0..table.rows()).map(|row| column.as_ref().map_or(0, |column| column.int(row))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rules;

    fn property(name: u16, subtype: u16, cost_table: u8, cost_value: u16) -> Option<Property> {
        rules().property(&RawProperty { name, subtype, cost_table, cost_value, param1_value: 0 })
    }

    #[test]
    fn amounts_come_from_the_table_that_belongs_to_the_property() {
        let wisdom = Ability::Wisdom;
        assert_eq!(property(0, 4, 9, 3), Some(Property::Ability { ability: wisdom, amount: 3 }), "not from table 9");
        assert_eq!(property(19, 4, 0, 2), Some(Property::AbilityPenalty { ability: wisdom, amount: 2 }));
        assert_eq!(property(17, 8, 0, 2), Some(Property::DamageResistance { types: DamageTypes::FIRE, amount: 10 }));
        assert_eq!(property(16, 1, 0, 1), Some(Property::DamageReduction { amount: 5, power: 2 }));
        assert_eq!(property(8, 0, 0, 3), Some(Property::AttackPenalty { amount: 3 }));
    }

    #[test]
    fn some_properties_have_the_amount_itself() {
        assert_eq!(property(36, 2, 1, 6), Some(Property::Skill { skill: Skill::Stealth, amount: 6 }));
        assert_eq!(property(35, 0, 2, 9), Some(Property::Regeneration(9)), "table 2 has no row 9");
        assert_eq!(property(55, 0, 1, 4), Some(Property::BoltDeflection(4)));
    }

    #[test]
    fn the_second_game_has_limits_of_its_own() {
        let ability = Ability::Wisdom;
        assert_eq!(property(69, 4, 26, 1), Some(Property::LimitAbility { ability, score: 14 }));
        assert_eq!(property(60, 1, 0, 0), Some(Property::LimitGender(1)));
        assert_eq!(property(62, 0, 0, 0), Some(Property::LimitPerson(0)));
        assert_eq!(property(68, 0, 2, 9), Some(Property::MoreDexterity(9)), "the amount itself");
    }

    #[test]
    fn rows_that_the_original_ignores_are_nothing() {
        assert_eq!(property(41, 0, 20, 3), None, "the other penalty to hit");
        assert_eq!(property(0, 6, 1, 1), None, "there is no seventh ability");
        assert_eq!(property(999, 0, 0, 0), None);
        assert_eq!(
            property(14, 0, 24, 1),
            Some(Property::DamageImmunity { types: DamageTypes::BLUDGEONING, percent: 0 })
        );
    }

    #[test]
    fn enhancement_adds_to_damage_by_the_row_of_its_amount() {
        let Some(Property::Enhancement { amount, damage, .. }) = property(5, 0, 2, 6) else { panic!("an enhancement") };
        assert_eq!((amount, damage.min(), damage.max()), (6, 1, 4), "6 more to hit, but one die of four damage");
    }

    #[test]
    fn a_bonus_against_neutrals_counts_against_all() {
        let versus = |name, group| match property(name, group, 2, 1) {
            Some(Property::Attack { versus, .. } | Property::Defence { versus, .. }) => versus.alignment,
            other => panic!("{other:?}"),
        };
        assert_eq!([versus(39, 1), versus(39, 3)], [None, Some(AlignmentGroup::Dark)]);
        assert_eq!(versus(2, 1), Some(AlignmentGroup::Neutral), "defence keeps the two apart");
    }

    #[test]
    fn the_number_after_the_last_race_stands_for_all_races() {
        let race = |number| match property(40, number, 2, 1) {
            Some(Property::Attack { versus, .. }) => versus.race,
            other => panic!("{other:?}"),
        };
        assert_eq!([race(5), race(2), race(7)], [Some(Race::DROID), Some(Race(2)), None]);
    }

    #[test]
    fn a_save_against_an_element_is_read_as_one_of_the_three() {
        assert_eq!(property(26, 2, 0, 3), Some(Property::Save { save: Some(Save::Reflex), amount: 3 }));
        assert_eq!(property(26, 9, 0, 3), Some(Property::Save { save: None, amount: 3 }));
        assert_eq!(property(34, 3, 0, 1), Some(Property::SavePenalty { save: Some(Save::Will), amount: 1 }));
    }

    #[test]
    fn on_hit_effects_have_their_chance_in_a_table_or_none() {
        let on_hit = |subtype, param1_value| {
            let raw = RawProperty { name: 32, subtype, cost_table: 0, cost_value: 1, param1_value };
            let Some(Property::OnHit(on_hit)) = rules().property(&raw) else { panic!("on hit") };
            (on_hit.kind, on_hit.difficulty, on_hit.chance, on_hit.rounds)
        };
        assert_eq!(on_hit(1, 1), (OnHitKind::Stun, 14, 50, 3));
        assert_eq!(on_hit(7, 1), (OnHitKind::Poison, 14, 100, 0));
        assert_eq!(on_hit(11, 0), (OnHitKind::Knockdown, 14, 100, 0));
        assert_eq!(on_hit(8, 1), (OnHitKind::SlayRace, 14, 0, 0), "which never happens");
    }

    #[test]
    fn powers_of_items_run_out() {
        let uses = |row| match property(10, 7, 3, row) {
            Some(Property::Power { power: PowerId(7), uses }) => Some(uses),
            _ => None,
        };
        assert_eq!([uses(1), uses(2), uses(6)], [Some(Uses::Once), Some(Uses::Charges(5)), Some(Uses::Charges(1))]);
        assert_eq!([uses(8), uses(12)], [Some(Uses::PerDay(1)), Some(Uses::PerDay(5))]);
        assert_eq!([uses(13), uses(14), uses(0)], [Some(Uses::Unlimited), Some(Uses::Minutes(1)), None]);
    }
}
