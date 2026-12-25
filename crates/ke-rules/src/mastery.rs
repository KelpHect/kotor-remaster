use crate::{Ability, Change, ClassId, Creature, DamageTypes, EffectKind, Immunity, Versus, WeaponPlace};

/// The three ways of a Jedi, which the later classes of K2 go on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Guardian,
    Consular,
    Sentinel,
}

impl Way {
    fn of(class: ClassId) -> Option<Self> {
        match class {
            ClassId::JEDI_GUARDIAN | ClassId::WEAPON_MASTER | ClassId::MARAUDER => Some(Self::Guardian),
            ClassId::JEDI_CONSULAR | ClassId::JEDI_MASTER | ClassId::SITH_LORD => Some(Self::Consular),
            ClassId::JEDI_SENTINEL | ClassId::WATCHMAN | ClassId::ASSASSIN => Some(Self::Sentinel),
            _ => None,
        }
    }
}

impl Creature<'_> {
    /// What it gains from being as light or as dark as one can be. The effects last as long as its alignment stays at 100 or
    /// at 0, and each of its classes adds its own. K1 0x004dee90 and 0x004df160, K2 0x005a9730 and 0x005a9ba0.
    ///
    /// Everybody gets the Force points of the dark side, the rest is for the player's own character.
    pub fn mastery(&self) -> Vec<EffectKind> {
        let ways = || self.sheet.classes.iter().filter_map(|entry| Way::of(entry.class));
        let is_player = self.sheet.is_player();
        let ability = |ability| vec![EffectKind::Ability { change: Change::Increase, ability, amount: 3 }];
        match self.sheet.alignment.value() {
            100 if is_player => {
                let gain = |way| match way {
                    Way::Guardian => ability(Ability::Strength),
                    Way::Consular => ability(self.rules.profile.light_consular_gains),
                    Way::Sentinel => ability(Ability::Constitution),
                };
                ways().flat_map(gain).collect()
            }
            0 => {
                let gain = |way| match way {
                    Way::Guardian => {
                        [WeaponPlace::MainHand, WeaponPlace::OffHand].map(|place| self.dark_blow(place)).to_vec()
                    }
                    Way::Consular => vec![],
                    Way::Sentinel => self.rules.profile.dark_sentinel_gains.map_or(
                        vec![EffectKind::Immunity { to: Immunity::Poison, versus: Versus::default() }],
                        ability,
                    ),
                };
                let force = ways().any(|way| way == Way::Consular).then_some(EffectKind::MaxForcePoints(50));
                force.into_iter().chain(ways().filter(|_| is_player).flat_map(gain)).collect()
            }
            _ => vec![],
        }
    }

    /// The hit points and Force points that the player's character gets at once with that, when it could have `before` at
    /// most until then. On the dark side each of its classes counts.
    pub fn mastery_points(&self, before: (i32, i32)) -> (i32, i32) {
        if !self.sheet.is_player() {
            return (0, 0);
        }
        let consulars = self.sheet.classes.iter().filter(|entry| Way::of(entry.class) == Some(Way::Consular)).count();
        let force_points =
            if self.sheet.alignment.value() == 0 { 50 * consulars as i32 } else { self.max_force_points() - before.1 };
        (self.max_hit_points() - before.0, force_points)
    }

    fn dark_blow(&self, place: WeaponPlace) -> EffectKind {
        EffectKind::Damage {
            change: Change::Increase,
            bonus: self.rules.damage_bonus(8),
            types: DamageTypes::BLUDGEONING | DamageTypes::PIERCING,
            weapon: Some(place),
            versus: Versus::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, rules, sheet};
    use crate::{Alignment, ClassLevels, Equipment, Growth, Rules, Sheet};

    fn mastery(rules: &Rules, alignment: i32, classes: &[ClassId], growth: Option<Growth>) -> Vec<EffectKind> {
        let mut sheet = Sheet { alignment: Alignment::new(alignment), ..sheet(3, 1) };
        let entry = |class: &ClassId| ClassLevels { class: *class, ..sheet.classes[0].clone() };
        sheet.classes = classes.iter().map(entry).collect();
        sheet.growth = growth.unwrap_or(sheet.growth);
        creature(rules, &sheet, &Equipment::default(), &[]).mastery()
    }

    fn three_more(ability: Ability) -> EffectKind {
        EffectKind::Ability { change: Change::Increase, ability, amount: 3 }
    }

    #[test]
    fn each_way_of_the_light_makes_something_else_stronger() {
        let light = |rules: &Rules, class| mastery(rules, 100, &[class], None);
        let ways = [ClassId::JEDI_GUARDIAN, ClassId::JEDI_CONSULAR, ClassId::JEDI_SENTINEL];
        let gains = |rules: &Rules| ways.map(|class| light(rules, class));
        let expected = |abilities: [Ability; 3]| abilities.map(|ability| vec![three_more(ability)]);
        assert_eq!(gains(&rules()), expected([Ability::Strength, Ability::Charisma, Ability::Constitution]));
        assert_eq!(gains(&k2_rules()), expected([Ability::Strength, Ability::Wisdom, Ability::Constitution]));
        assert_eq!(mastery(&rules(), 99, &ways, None), []);
        assert_eq!(light(&rules(), ClassId::SOLDIER), []);
        let both = [ClassId::JEDI_GUARDIAN, ClassId::WEAPON_MASTER];
        assert_eq!(
            mastery(&k2_rules(), 100, &both, None),
            [three_more(Ability::Strength), three_more(Ability::Strength)]
        );
        let friend = Growth::Total { hit_points: 1, force_points: 1 };
        assert_eq!(mastery(&rules(), 100, &ways, Some(friend)), [], "only the player");
    }

    #[test]
    fn the_dark_side_gives_force_points_to_everybody() {
        let friend = || Some(Growth::Total { hit_points: 1, force_points: 1 });
        let ways = [ClassId::JEDI_CONSULAR, ClassId::JEDI_SENTINEL];
        let more_force = EffectKind::MaxForcePoints(50);
        assert_eq!(mastery(&rules(), 0, &ways, friend()), std::slice::from_ref(&more_force));
        let immune = EffectKind::Immunity { to: Immunity::Poison, versus: Versus::default() };
        assert_eq!(mastery(&rules(), 0, &ways, None), [more_force.clone(), immune]);
        assert_eq!(mastery(&k2_rules(), 0, &ways, None), [more_force, three_more(Ability::Dexterity)]);
        assert_eq!(mastery(&rules(), 1, &ways, None), []);
        let lords = [ClassId::JEDI_CONSULAR, ClassId::SITH_LORD];
        assert_eq!(mastery(&k2_rules(), 0, &lords, None).len(), 1, "it doesn't come twice");
    }

    #[test]
    fn the_player_gets_the_points_of_a_mastery_at_once() {
        let rules = k2_rules();
        let points = |alignment, growth: Option<Growth>, before| {
            let mut sheet = Sheet { alignment: Alignment::new(alignment), ..sheet(3, 1) };
            let entry = |class| ClassLevels { class, ..sheet.classes[0].clone() };
            sheet.classes = [ClassId::JEDI_CONSULAR, ClassId::SITH_LORD].map(entry).to_vec();
            sheet.growth = growth.unwrap_or(sheet.growth);
            let equipment = Equipment::default();
            let creature = creature(&rules, &sheet, &equipment, &[]);
            let most = (creature.max_hit_points(), creature.max_force_points());
            creature.mastery_points((most.0 - before, most.1 - before))
        };
        assert_eq!(points(100, None, 7), (7, 7), "as many as it can have more now");
        assert_eq!(points(0, None, 0), (0, 100), "once for each class");
        assert_eq!(points(0, Some(Growth::Total { hit_points: 1, force_points: 1 }), 7), (0, 0));
    }

    #[test]
    fn a_dark_guardian_hits_harder_with_both_hands() {
        let rules = rules();
        let blows = mastery(&rules, 0, &[ClassId::JEDI_GUARDIAN], None);
        let hands = blows.iter().map(|blow| match blow {
            EffectKind::Damage { change: Change::Increase, bonus, weapon, .. } => (bonus.max(), *weapon),
            other => panic!("{other:?}"),
        });
        assert_eq!(hands.collect::<Vec<_>>(), [(6, Some(WeaponPlace::MainHand)), (6, Some(WeaponPlace::OffHand))]);
    }
}
