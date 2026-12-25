use crate::{Creature, Danger, Dice, OnHit, OnHitKind, Opponent, Property, Save, SaveRoll, Strike};

/// Whether an effect that a weapon has on hits comes about, and the saving throw against it, if there was one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnHitRoll {
    pub works: bool,
    pub save: Option<SaveRoll>,
}

impl Creature<'_> {
    /// What the weapon behind an attack does to whom it hits, in the order in which it happens.
    pub fn on_hits(&self, strike: Strike) -> impl Iterator<Item = &OnHit> {
        let properties = self.weapon(strike).into_iter().flat_map(|(item, _)| item.active());
        properties.filter_map(|property| match property {
            Property::OnHit(on_hit) => Some(on_hit),
            _ => None,
        })
    }

    /// Rolls whether such an effect comes about on this creature, which `attacker` has hit. K1 0x005bafa0, K2 0x006e2fa0.
    ///
    /// Draws the chance, unless the effect always works or never lasts, and then the saving throw.
    pub fn roll_on_hit(&self, on_hit: &OnHit, attacker: Option<Opponent>, dice: &mut impl Dice) -> OnHitRoll {
        let save = match on_hit.kind {
            OnHitKind::Sleep | OnHitKind::Stun | OnHitKind::Confusion => {
                Some((Save::Will, Some(Danger::MindAffecting)))
            }
            OnHitKind::Paralysis => Some((Save::Fortitude, Some(Danger::Paralysis))),
            OnHitKind::Fear => Some((Save::Will, Some(Danger::Fear))),
            OnHitKind::Slow => Some((Save::Will, None)),
            OnHitKind::AbilityDamage => Some((Save::Reflex, None)),
            OnHitKind::SlayRace | OnHitKind::SlayAlignment => Some((Save::Fortitude, Some(Danger::Death))),
            OnHitKind::Knockdown => Some((Save::Fortitude, None)),
            // Poison brings throws of its own later.
            OnHitKind::Poison | OnHitKind::Death => None,
        };
        let lasts = matches!(
            on_hit.kind,
            OnHitKind::Sleep
                | OnHitKind::Stun
                | OnHitKind::Paralysis
                | OnHitKind::Confusion
                | OnHitKind::Fear
                | OnHitKind::Slow
        );
        let happens = if lasts {
            on_hit.chance > 0 && on_hit.rounds > 0 && dice.below(100) < on_hit.chance
        } else {
            on_hit.chance == 100 || dice.below(100) < on_hit.chance
        };
        let mut roll = |(save, danger)| self.roll_save(save, on_hit.difficulty, danger, attacker, dice);
        let save = save.filter(|_| happens).map(&mut roll);
        OnHitRoll { works: happens && save.is_none_or(|save| !save.result.is_safe()), save }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, dice, item, rules, sheet};
    use crate::{Equipment, RawProperty, SaveResult, Slot};

    fn on_hit(kind: OnHitKind, chance: i32, rounds: i32) -> OnHit {
        OnHit { kind, difficulty: 11, chance, rounds, parameter: 0 }
    }

    /// Whether the effect works on someone without any bonus, and whether he rolled for it, with these dice.
    fn roll(on_hit: &OnHit, shown: &[u16]) -> (bool, Option<SaveResult>) {
        let mut left = shown.len();
        let mut roll = dice(shown.iter().copied());
        let mut counted = || {
            left -= 1;
            roll()
        };
        let (rules, sheet, equipment) = (rules(), sheet(1, 1), Equipment::default());
        let roll = creature(&rules, &sheet, &equipment, &[]).roll_on_hit(on_hit, None, &mut counted);
        assert_eq!(left, 0, "every die of {shown:?} is rolled");
        (roll.works, roll.save.map(|save| save.result))
    }

    #[test]
    fn an_effect_with_a_duration_has_a_chance_and_a_save() {
        let stun = on_hit(OnHitKind::Stun, 25, 2);
        assert_eq!(roll(&stun, &[26]), (false, None), "25 of 100 numbers from 0");
        assert_eq!(roll(&stun, &[25, 11]), (false, Some(SaveResult::Saved)));
        assert_eq!(roll(&stun, &[25, 10]), (true, Some(SaveResult::Failed)));
        assert_eq!(
            [on_hit(OnHitKind::Stun, 0, 2), on_hit(OnHitKind::Stun, 25, 0)].map(|it| roll(&it, &[]).0),
            [false; 2]
        );
    }

    #[test]
    fn each_effect_is_resisted_by_its_own_save() {
        let save = |kind| {
            let (rules, sheet, equipment) = (rules(), sheet(1, 1), Equipment::default());
            let target = creature(&rules, &sheet, &equipment, &[]);
            target.roll_on_hit(&on_hit(kind, 100, 1), None, &mut || 0).save.map(|save| save.save)
        };
        let mind = [OnHitKind::Sleep, OnHitKind::Stun, OnHitKind::Confusion, OnHitKind::Fear, OnHitKind::Slow];
        assert_eq!(mind.map(save), [Some(Save::Will); 5]);
        assert_eq!([OnHitKind::Paralysis, OnHitKind::Knockdown].map(save), [Some(Save::Fortitude); 2]);
        assert_eq!(
            [OnHitKind::AbilityDamage, OnHitKind::Poison, OnHitKind::Death].map(save),
            [Some(Save::Reflex), None, None]
        );
    }

    #[test]
    fn slaying_a_race_is_rolled_for_and_never_works() {
        assert_eq!(roll(&on_hit(OnHitKind::SlayRace, 0, 0), &[1]), (false, None));
        assert_eq!(roll(&on_hit(OnHitKind::Poison, 100, 0), &[]), (true, None), "poison always gets in");
    }

    #[test]
    fn a_weapon_says_what_it_does_to_whom_it_hits() {
        let rules = rules();
        let raw = |subtype| RawProperty { name: 32, subtype, cost_table: 0, cost_value: 1, param1_value: 1 };
        let properties = [7, 1].map(|subtype| rules.property(&raw(subtype)).expect("a property"));
        let mut equipment = Equipment::default();
        equipment.put(Slot::RightWeapon, item(1, 0, &properties));
        let sheet = sheet(0, 1);
        let fighter = creature(&rules, &sheet, &equipment, &[]);
        let kinds = |strike| fighter.on_hits(strike).map(|on_hit| on_hit.kind).collect::<Vec<_>>();
        assert_eq!(kinds(Strike::MainHand), [OnHitKind::Poison, OnHitKind::Stun]);
        assert_eq!(kinds(Strike::Unarmed), []);
    }
}
