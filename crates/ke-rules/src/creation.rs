use crate::{Abilities, Ability, Alignment, ClassId, ClassLevels, Growth, Race, SaveBonuses, Sheet, SkillRanks};

impl Sheet {
    /// A new character of `class` before its first level. [`LevelUp`](crate::LevelUp) makes that one.
    pub fn new(class: ClassId, abilities: Abilities) -> Self {
        Self {
            race: Race::Human,
            subrace: 0,
            abilities,
            classes: vec![ClassLevels { class, level: 0, drained: 0, powers: vec![] }],
            feats: vec![],
            skills: SkillRanks::default(),
            skill_points: 0,
            alignment: Alignment::NEUTRAL,
            experience: 0,
            natural_defence: 0,
            save_bonuses: SaveBonuses::default(),
            growth: Growth::Levels(vec![]),
        }
    }
}

/// The abilities of a new character while the player buys them with points. K1 0x006f7600.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityPurchase {
    scores: Abilities,
    points: u8,
}

impl AbilityPurchase {
    const LEAST: u8 = 8;
    const MOST: u8 = 18;

    /// The scores so far.
    pub fn scores(&self) -> Abilities {
        self.scores
    }

    /// The points that are left. The original doesn't let the player go on before all are spent. K1 0x006f7330.
    pub fn points(&self) -> u8 {
        self.points
    }

    /// What the next point of an ability costs that has `score` now. K1 0x006f6bb0.
    pub fn cost(score: u8) -> u8 {
        match score {
            ..=13 => 1,
            14 | 15 => 2,
            16.. => 3,
        }
    }

    /// Buys a point of `ability`. Returns whether that was possible.
    pub fn raise(&mut self, ability: Ability) -> bool {
        let score = self.scores[ability];
        let can = score < Self::MOST && Self::cost(score) <= self.points;
        if can {
            self.scores[ability] += 1;
            self.points -= Self::cost(score);
        }
        can
    }

    /// Gives a point of `ability` back. Returns whether there was one.
    pub fn lower(&mut self, ability: Ability) -> bool {
        let can = self.scores[ability] > Self::LEAST;
        if can {
            self.scores[ability] -= 1;
            self.points += Self::cost(self.scores[ability]);
        }
        can
    }

    /// Buys all scores anew, up to those that a class recommends. K1 0x006effd0.
    pub fn recommend(&mut self, recommended: Abilities) {
        *self = Self::default();
        for ability in Ability::ALL {
            while self.scores[ability] < recommended[ability] && self.raise(ability) {}
        }
    }
}

impl Default for AbilityPurchase {
    /// 8 for everything, and 30 points.
    fn default() -> Self {
        Self { scores: Abilities::new([Self::LEAST; 6]), points: 30 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_scores_cost_more() {
        let mut purchase = AbilityPurchase::default();
        let mut left = vec![];
        while purchase.raise(Ability::Wisdom) {
            left.push(purchase.points());
        }
        assert_eq!(left, [29, 28, 27, 26, 25, 24, 22, 20, 17, 14]);
        assert_eq!(purchase.scores()[Ability::Wisdom], 18, "the most there is");
        assert!(purchase.lower(Ability::Wisdom) && purchase.points() == 17, "it gives back what it cost");
        assert!(!purchase.lower(Ability::Strength), "8 is the least");
    }

    #[test]
    fn a_point_that_is_too_dear_is_not_bought() {
        let mut purchase = AbilityPurchase::default();
        for ability in [Ability::Strength, Ability::Dexterity] {
            while purchase.raise(ability) {}
        }
        assert_eq!((purchase.points(), purchase.scores()[Ability::Dexterity]), (1, 17));
        purchase.lower(Ability::Dexterity);
        purchase.raise(Ability::Constitution);
        purchase.raise(Ability::Constitution);
        assert_eq!(purchase.points(), 2);
        assert!(!purchase.raise(Ability::Dexterity), "the 17th point costs 3");
    }

    #[test]
    fn recommended_scores_are_bought_like_others() {
        let mut purchase = AbilityPurchase::default();
        purchase.raise(Ability::Charisma);
        let recommended = Abilities::new([14, 14, 14, 10, 10, 10]);
        purchase.recommend(recommended);
        assert_eq!((purchase.scores(), purchase.points()), (recommended, 6));
    }
}
