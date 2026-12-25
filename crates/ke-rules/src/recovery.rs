use crate::table::{Source, TableError};
use crate::{Ability, AlignmentGroup, Creature, EffectKind, FeatId, Form, Pool, Skill};
use ke_formats::{Game, TwoDa};

/// How members of the party get points back by themselves.
#[derive(Clone, Debug)]
pub(crate) enum Recovery {
    /// K1: a share of the most points in percent, each second.
    Share { fighting: Shares, resting: Shares },
    /// K2: points, each in its own time.
    Points(Points),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shares {
    hit_points: f32,
    force_points: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Points {
    /// The seconds in which the hit points below come back.
    hit_point_time: f32,
    fighting_hit_points: f32,
    resting_hit_points: f32,
    /// For each point of the constitution modifier.
    constitution: f32,
    /// For each rank in the skill that heals.
    skill: f32,
    /// The seconds in which all Force points come back, at a rate of 1.
    force_point_time: f32,
    fighting_force_rate: f32,
    resting_force_rate: f32,
    /// For each point of the wisdom modifier.
    wisdom: f32,
}

impl Recovery {
    /// K1 0x005c2c20.
    pub fn read<F: FnMut(&str) -> Option<TwoDa>>(game: Game, source: &mut Source<F>) -> Result<Self, TableError> {
        let table = source.table("regeneration")?;
        if game == Game::K1 {
            let (hit_points, force_points) = (table.column("healthregen")?, table.column("forceregen")?);
            let row = |row| Shares { hit_points: hit_points.float(row), force_points: force_points.float(row) };
            return Ok(Self::Share { fighting: row(0), resting: row(1) });
        }
        let values = table.column("value")?;
        let value = |label: &str| table.row(label).map_or(0.0, |row| values.float(row));
        Ok(Self::Points(Points {
            hit_point_time: value("timeperhp"),
            fighting_hit_points: value("incombathpbase"),
            resting_hit_points: value("outofcombathpbase"),
            constitution: value("conmodbonus"),
            // The program misspells the row, so that it doesn't find it and the skill never helps. K2 0x0056a230.
            skill: value("skillrankbons"),
            force_point_time: value("fpregentime"),
            fighting_force_rate: value("incombatfpbase"),
            resting_force_rate: value("outofcombatfpbase"),
            wisdom: value("wismodbonus"),
        }))
    }
}

/// What a creature is doing while points come back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Respite {
    pub is_fighting: bool,
    /// Force points beyond the usual limit that effects lend it.
    pub extra_force_points: i32,
    /// K2: how strong the Force is in the room, from the area's list of rooms.
    pub room_force: i32,
}

impl Creature<'_> {
    /// How many points come back each second. The game adds them up and gives out whole ones. K1 0x004fe210.
    ///
    /// In K2 a weak constitution makes hit points go away in a fight, down to the last one.
    pub fn recovery(&self, pool: Pool, respite: &Respite) -> f32 {
        let most = match pool {
            Pool::HitPoints => self.max_hit_points(),
            Pool::ForcePoints => self.max_force_points() + respite.extra_force_points,
        };
        match &self.rules.recovery {
            Recovery::Share { fighting, resting } => {
                let shares = if respite.is_fighting { fighting } else { resting };
                let share = if pool == Pool::HitPoints { shares.hit_points } else { shares.force_points };
                ((f64::from(most) * (f64::from(share) * 0.01)) as f32).max(LEAST)
            }
            Recovery::Points(points) if pool == Pool::HitPoints => {
                self.hit_points_back(points, respite) / points.hit_point_time.max(LEAST)
            }
            Recovery::Points(points) => {
                most as f32 * (self.force_rate(points, respite) / points.force_point_time.max(LEAST))
            }
        }
    }

    /// K2 0x0056a230.
    fn hit_points_back(&self, points: &Points, respite: &Respite) -> f32 {
        let base = if respite.is_fighting { points.fighting_hit_points } else { points.resting_hit_points };
        let skill = if self.sheet.race == crate::Race::DROID { Skill::Repair } else { Skill::TreatInjury };
        let mut back = base
            + self.modifier(Ability::Constitution) as f32 * points.constitution
            + f32::from(self.sheet.skills.get(skill)) * points.skill;
        if self.has_feat(FeatId::REGENERATE_HIT_POINTS) {
            back += 0.5;
        }
        // Whatever percentage such an effect has, it doubles the rate.
        let faster = |kind: &EffectKind| matches!(kind, EffectKind::RecoveryRate { pool: Pool::HitPoints, .. });
        self.effects.iter().filter(|effect| faster(&effect.kind)).fold(back, |back, _| back * 2.0)
    }

    /// The Force points that come back, as a share of all in the time that this takes. K2 0x0056a800.
    fn force_rate(&self, points: &Points, respite: &Respite) -> f32 {
        let mut rate = match self.active_form() {
            _ if !respite.is_fighting => points.resting_force_rate,
            Some(Form::Niman) => points.resting_force_rate * 0.3,
            Some(Form::ForceAffinity) => points.resting_force_rate * 0.6,
            _ => points.fighting_force_rate,
        };
        rate += self.modifier(Ability::Wisdom) as f32 * points.wisdom;
        if self.has_feat(FeatId::REGENERATE_FORCE_POINTS) {
            rate += 0.25;
        }
        for effect in self.effects {
            if let EffectKind::RecoveryRate { pool: Pool::ForcePoints, percent } = effect.kind {
                rate += percent as f32 / 100.0;
            }
        }
        if self.active_form() == Some(Form::ForceFocus) {
            rate += 0.5;
        }
        let room = respite.room_force as f32 * rate / 100.0;
        match self.sheet.alignment.group() {
            AlignmentGroup::Light => rate + room,
            AlignmentGroup::Dark => rate - room,
            AlignmentGroup::Neutral => rate,
        }
    }
}

/// The original never lets a rate or a time become 0.
const LEAST: f32 = 0.0001;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, rules, sheet};
    use crate::{Abilities, Effect, Equipment, Item, Rules, Sheet, SkillRanks, Slot, Source as From};

    fn recovery(rules: &Rules, sheet: &Sheet, pool: Pool, respite: Respite) -> f32 {
        creature(rules, sheet, &Equipment::default(), &[]).recovery(pool, &respite)
    }

    const FIGHTING: Respite = Respite { is_fighting: true, extra_force_points: 0, room_force: 0 };

    #[test]
    fn in_k1_a_share_of_the_force_comes_back_after_a_fight() {
        let rules = rules();
        let jedi = sheet(3, 5);
        let force = |respite| recovery(&rules, &jedi, Pool::ForcePoints, respite);
        assert_eq!([force(FIGHTING), force(Respite::default())], [0.0001, 0.8], "2 percent of 40");
        assert_eq!(force(Respite { extra_force_points: 10, ..Respite::default() }), 1.0);
        assert_eq!(recovery(&rules, &jedi, Pool::HitPoints, Respite::default()), 0.0001);
    }

    #[test]
    fn in_k2_the_constitution_brings_hit_points_back() {
        let rules = k2_rules();
        let with = |constitution| Sheet {
            abilities: Abilities::new([10, 10, constitution, 10, 10, 10]),
            skills: SkillRanks::new([0, 0, 0, 0, 0, 0, 0, 20]),
            ..sheet(0, 5)
        };
        let back = |constitution, respite| recovery(&rules, &with(constitution), Pool::HitPoints, respite);
        assert_eq!([back(10, Respite::default()), back(14, Respite::default())], [0.25, 0.5], "1 and 2 in 4 seconds");
        assert_eq!([back(14, FIGHTING), back(8, FIGHTING)], [0.25, -0.125]);
    }

    #[test]
    fn in_k2_the_room_helps_one_side_of_the_force_and_hurts_the_other() {
        let rules = k2_rules();
        let force = |alignment, room_force| {
            let jedi = Sheet { alignment: crate::Alignment::new(alignment), ..sheet(3, 5) };
            recovery(&rules, &jedi, Pool::ForcePoints, Respite { room_force, ..Respite::default() })
        };
        assert_eq!([force(80, 50), force(50, 50), force(20, 50)], [1.5, 1.0, 0.5], "40 points in 40 seconds");
        assert_eq!(force(20, -50), 1.5);
    }

    #[test]
    fn some_forms_keep_the_force_flowing_in_a_fight() {
        let rules = k2_rules();
        let jedi = sheet(3, 5);
        let mut equipment = Equipment::default();
        let force = |equipment: &Equipment, form| {
            let creature = Creature { form, ..creature(&rules, &jedi, equipment, &[]) };
            creature.recovery(Pool::ForcePoints, &FIGHTING)
        };
        assert_eq!([force(&equipment, None), force(&equipment, Some(Form::ForceAffinity))], [0.25, 0.6]);
        assert_eq!(force(&equipment, Some(Form::Niman)), 0.25, "it needs a lightsaber");
        let saber: Item = crate::testing::item(1, 8, &[]);
        equipment.put(Slot::RightWeapon, saber);
        assert_eq!(force(&equipment, Some(Form::Niman)), 0.3);
        assert_eq!(force(&equipment, Some(Form::ForceFocus)), 0.75);
    }

    #[test]
    fn effects_double_one_rate_and_add_to_the_other() {
        let rules = k2_rules();
        let (jedi, equipment) = (sheet(3, 5), Equipment::default());
        let effect = |pool| Effect { kind: EffectKind::RecoveryRate { pool, percent: 50 }, source: From::default() };
        let effects = [effect(Pool::HitPoints), effect(Pool::ForcePoints)];
        let creature = creature(&rules, &jedi, &equipment, &effects);
        let back = [Pool::HitPoints, Pool::ForcePoints].map(|pool| creature.recovery(pool, &Respite::default()));
        assert_eq!(back, [0.5, 1.5]);
    }
}
