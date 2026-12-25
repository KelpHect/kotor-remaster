//! Which creatures an encounter brings in.

use ke_formats::TwoDa;
use ke_math::real::{ln, pow};
use ke_reflect::Reflect;

use crate::Dice;
use crate::table::{Source, TableError};

/// How encounters weigh the strength of creatures.
#[derive(Clone, Debug)]
pub struct EncounterRules {
    /// The least challenge ratings of the steps below 1.
    fractions: [f32; 4],
    /// The levels that each difficulty adds.
    difficulties: Vec<i32>,
}

/// A creature that an encounter can bring in.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Candidate {
    /// Its challenge rating.
    pub rating: f32,
    /// Whether it comes only once at a time.
    pub is_single: bool,
    /// K2: how many of it always come, as long as there is room. Single ones don't mind it.
    pub guaranteed: i32,
}

/// How many creatures an encounter wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crowd {
    /// It fills up to so many.
    pub least: i32,
    /// It never brings in more than so many.
    pub most: i32,
    /// How many of its creatures are there already.
    pub alive: i32,
}

/// Points for a level more. Creatures are worth 1.5 times as much with each.
const STEP: f64 = 1.5;

impl EncounterRules {
    pub(crate) fn read<F: FnMut(&str) -> Option<TwoDa>>(source: &mut Source<F>) -> Result<Self, TableError> {
        let (fractions, difficulties) = (source.table("fractionalcr")?, source.table("encdifficulty")?);
        let (least, level) = (fractions.column("min")?, difficulties.column("value")?);
        Ok(Self {
            fractions: [0, 1, 2, 3].map(|row| least.float(row)),
            difficulties: (0..difficulties.rows()).map(|row| level.int(row)).collect(),
        })
    }

    /// The levels that a row of `encdifficulty.2da` adds, unless there is no such row.
    pub fn difficulty(&self, row: i32) -> Option<i32> {
        self.difficulties.get(usize::try_from(row).ok()?).copied()
    }

    /// What a creature of this challenge rating or level is worth. K1 0x005919e0.
    pub fn points(&self, rating: f32) -> f64 {
        if rating > 0.0 && rating < 1.0 {
            let steps = self.fractions.iter().take_while(|least| rating < **least).count();
            return pow(STEP, -(steps as f64));
        }
        // The values of whole levels come from a table of 32-bit numbers. In between, the level below counts.
        if (0.0..=50.0).contains(&rating) {
            pow(STEP, rating.trunc().into()) as f32 as f64
        } else {
            pow(STEP, rating.into())
        }
    }

    /// K1: what an encounter may spend on creatures when its enemies are worth `enemies` points together. Four enemies of
    /// a level make up for one of the encounter's difficulty. K1 0x005931d0.
    pub fn budget(&self, enemies: f32, difficulty: i32) -> f64 {
        if enemies == 0.0 {
            return 0.0;
        }
        let level = difficulty + (ln(f64::from(enemies) * 0.25) / ln(STEP) + 0.5) as i32;
        self.points((level - 1) as f32)
    }

    /// K1: the creatures of a wave, as places in the list, which has the strongest first. `budget` is lost when not even
    /// the weakest creature could be paid with it. K1 0x005935d0.
    pub fn choose(&self, candidates: &[Candidate], budget: &mut f32, crowd: Crowd, dice: &mut impl Dice) -> Vec<usize> {
        let points = |candidate: &Candidate| self.points(candidate.rating) as f32;
        let members = candidates.iter().map(|it| Member { candidate: *it, points: points(it), is_used: false });
        let mut wave = Wave { rules: self, members: members.collect(), crowd, picks: Vec::new() };
        let cheapest = wave.members.last().map_or(0.0, |member| member.points);
        let wanted = crowd.least - crowd.alive;
        wave.spend(*budget, dice);
        if cheapest < *budget {
            for pick in (0..wave.picks.len()).rev() {
                if wave.count() >= wanted {
                    break;
                }
                wave.split(pick, cheapest);
            }
        }
        wave.fill(wanted, dice);
        if *budget < cheapest {
            *budget = 0.0;
        }
        wave.picks
    }
}

/// K2: the creatures of a wave, as places in the list, which has the strongest first. The strength of the enemies doesn't
/// matter any more. K2 0x006244c0.
pub fn choose_any(candidates: &[Candidate], crowd: Crowd, dice: &mut impl Dice) -> Vec<usize> {
    let spread = u16::try_from(crowd.most - crowd.least + 1).unwrap_or(0);
    let count = usize::try_from(crowd.least + dice.below(spread)).unwrap_or(0);
    let (singles, others): (Vec<usize>, Vec<usize>) =
        (0..candidates.len()).partition(|place| candidates[*place].is_single);
    let guaranteed = others.iter().flat_map(|place| {
        let copies = usize::try_from(candidates[*place].guaranteed).unwrap_or(0);
        std::iter::repeat_n(*place, copies)
    });
    let mut picks: Vec<usize> = singles.into_iter().chain(guaranteed).take(count).collect();
    while picks.len() < count && !others.is_empty() {
        picks.push(others[dice.below(others.len() as u16) as usize]);
    }
    picks
}

/// A wave that is being put together.
struct Wave<'a> {
    rules: &'a EncounterRules,
    members: Vec<Member>,
    crowd: Crowd,
    picks: Vec<usize>,
}

struct Member {
    candidate: Candidate,
    points: f32,
    /// Whether it was taken, which matters for those that come only once.
    is_used: bool,
}

impl Member {
    fn is_free(&self) -> bool {
        !self.candidate.is_single || !self.is_used
    }
}

impl Wave<'_> {
    fn count(&self) -> i32 {
        self.picks.len() as i32
    }

    fn take(&mut self, place: usize) {
        self.picks.push(place);
        self.members[place].is_used = true;
    }

    /// Takes the strongest creatures as long as the budget lasts. It may be overdrawn by a tenth. K1 0x00590f80.
    fn spend(&mut self, budget: f32, dice: &mut impl Dice) {
        let room = self.crowd.most - self.crowd.alive;
        let slack = f64::from(0.1 * budget);
        let mut left = budget;
        let is_too_much = |points: f32, left: f32| f64::from(points) > f64::from(left) + slack;
        let mut place = 0;
        while place < self.members.len() && self.count() < room && left > 0.0 {
            let Member { candidate: Candidate { rating, is_single, .. }, points, .. } = self.members[place];
            if is_single {
                // It comes for nothing. That it came is forgotten, so that it can come once more below.
                self.picks.push(place);
                place += 1;
                continue;
            }
            if rating == 0.0 || is_too_much(points, left) {
                place += 1;
                continue;
            }
            let equals = self.members[place..].iter().take_while(|member| member.candidate.rating == rating).count();
            if equals == 1 {
                while self.count() < room && !is_too_much(points, left) {
                    // The mark for having been used is only set on a copy. Creatures of which there can be many don't mind.
                    self.picks.push(place);
                    left -= points;
                }
            } else {
                // The first of the equals is counted as a single one, whatever it is.
                let singles =
                    self.members[place + 1..place + equals].iter().filter(|it| it.candidate.is_single).count() + 1;
                let mut seen = vec![false; equals];
                while self.count() < room {
                    let chosen = dice.below(equals as u16) as usize;
                    seen[chosen] = true;
                    let points = self.members[place + chosen].points;
                    if self.members[place + chosen].is_free() {
                        self.take(place + chosen);
                        left -= points;
                    }
                    if (singles == equals && seen.iter().all(|seen| *seen)) || is_too_much(points, left) {
                        break;
                    }
                }
            }
            place += equals;
        }
    }

    /// Takes several weaker creatures in place of one, when that isn't one of the weakest. K1 0x00592280.
    fn split(&mut self, pick: usize, cheapest: f32) {
        let points = self.rules.points(self.members[self.picks[pick]].candidate.rating);
        if points == f64::from(cheapest) {
            return;
        }
        self.picks.remove(pick);
        let mut left = points as f32;
        let most = left - 0.001;
        for place in 0..self.members.len() {
            if self.count() > self.crowd.least - self.crowd.alive {
                break;
            }
            let points = self.members[place].points;
            while points <= left && points <= most && self.count() < self.crowd.most && self.members[place].is_free() {
                self.take(place);
                left -= points;
            }
        }
    }

    /// Takes the weakest creatures until there are enough, then the next stronger ones. K1 0x00590b10.
    fn fill(&mut self, wanted: i32, dice: &mut impl Dice) {
        let mut last = 0.0;
        while self.count() < wanted {
            let Some(points) = self.members.iter().rfind(|it| it.points > last && it.is_free()).map(|it| it.points)
            else {
                return;
            };
            last = points;
            let is_equal = |member: &Member| member.points == points;
            let equals: Vec<usize> = (0..self.members.len()).filter(|place| is_equal(&self.members[*place])).collect();
            let all_single = equals.iter().all(|place| self.members[*place].candidate.is_single);
            let mut seen = vec![false; equals.len()];
            while self.count() < wanted {
                let chosen = dice.below(equals.len() as u16) as usize;
                seen[chosen] = true;
                if self.members[equals[chosen]].is_free() {
                    self.take(equals[chosen]);
                }
                if all_single && seen.iter().all(|seen| *seen) {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dice, rules};

    /// Candidates from challenge ratings. A negative one comes only once.
    fn list(ratings: &[f32]) -> Vec<Candidate> {
        let one = |rating: &f32| Candidate { rating: rating.abs(), is_single: *rating < 0.0, guaranteed: 0 };
        ratings.iter().map(one).collect()
    }

    fn choose(ratings: &[f32], budget: f32, least: i32, most: i32, shown: &[u16]) -> (Vec<usize>, f32) {
        let (rules, mut budget) = (rules(), budget);
        let mut dice = dice(shown.iter().copied());
        let crowd = Crowd { least, most, alive: 0 };
        let picks = rules.encounters().choose(&list(ratings), &mut budget, crowd, &mut dice);
        (picks, budget)
    }

    #[test]
    fn points_grow_by_half_with_each_level() {
        let rules = rules();
        let points = |rating| rules.encounters().points(rating);
        assert_eq!([0.0, 1.0, 2.0, 2.9, 3.0].map(points), [1.0, 1.5, 2.25, 2.25, 3.375]);
        assert_eq!(points(0.4), 1.0, "half a level is worth as much as none");
        let parts = [0.39, 0.3, 0.2, 0.15, 0.1].map(|rating| (1.0 / points(rating)).log(1.5).round());
        assert_eq!(parts, [1.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(points(-1.0), 1.0 / 1.5);
    }

    #[test]
    fn four_enemies_of_a_level_make_a_budget_of_their_level_and_the_difficulty() {
        let rules = rules();
        let rules = rules.encounters();
        let enemies = |count: f32, level: f32| count * rules.points(level) as f32;
        assert_eq!(rules.budget(enemies(4.0, 6.0), 0), rules.points(5.0));
        assert_eq!(rules.budget(enemies(4.0, 6.0), 2), rules.points(7.0));
        // One alone counts as somebody three levels below: the logarithm is cut, not rounded, when it is negative.
        assert_eq!(rules.budget(enemies(1.0, 6.0), 2), rules.points(4.0));
        assert_eq!(rules.budget(enemies(1.0, 1.0), 2), rules.points(0.0));
        assert_eq!(rules.budget(0.0, 9), 0.0);
        assert_eq!([rules.difficulty(3), rules.difficulty(5), rules.difficulty(-1)], [Some(5), None, None]);
    }

    #[test]
    fn the_strongest_that_can_be_paid_come_first() {
        // 1.5 to the sixth is 11.39, to the third 3.375.
        assert_eq!(choose(&[6.0, 3.0], 16.0, 1, 4, &[]).0, [0, 1], "the last one may cost a tenth too much");
        assert_eq!(choose(&[6.0, 3.0], 13.0, 1, 4, &[]).0, [0]);
        assert_eq!(choose(&[6.0, 3.0], 10.0, 1, 4, &[]).0, [1; 3], "3.25 are left for the third");
        assert_eq!(choose(&[6.0, 3.0], 9.0, 1, 4, &[]).0, [1, 1]);
        assert_eq!(choose(&[3.0], 100.0, 1, 4, &[]).0, [0; 4], "never more than the most");
    }

    #[test]
    fn one_that_comes_once_costs_nothing_and_can_come_again_to_fill_up() {
        assert_eq!(choose(&[-8.0, 6.0], 11.5, 2, 4, &[]).0, [0, 1]);
        // The second place is filled by the weakest that is free, which the first one still is.
        assert_eq!(choose(&[-8.0], 1.0, 2, 4, &[1]).0, [0, 0]);
    }

    #[test]
    fn equals_are_drawn_by_lot_and_single_ones_among_them_only_once() {
        let (picks, _) = choose(&[4.0, 4.0, 4.0], 16.0, 1, 9, &[3, 1, 2]);
        assert_eq!(picks, [2, 0, 1], "three of 5.06 each, the last one within the slack");
        let (picks, _) = choose(&[4.0, -4.0], 16.0, 1, 3, &[2, 2, 1]);
        assert_eq!(picks, [1, 0], "all have been drawn, and the first counts as a single one, too");
    }

    #[test]
    fn a_strong_one_is_split_when_there_are_too_few() {
        // 11.39 points, spent again on creatures of 3.375.
        assert_eq!(choose(&[6.0, 3.0], 11.5, 3, 6, &[]).0, [1, 1, 1]);
        // Too little for another one is left over, so the weakest fill up.
        assert_eq!(choose(&[6.0, 5.0], 11.5, 2, 6, &[1]).0, [1, 1]);
    }

    #[test]
    fn the_weakest_fill_up_and_the_rest_of_a_budget_that_buys_nothing_is_lost() {
        let (picks, left) = choose(&[9.0, 2.0, 2.4], 1.0, 3, 4, &[2, 1, 1]);
        assert_eq!((picks, left), (vec![2, 1, 1], 0.0), "2.0 and 2.4 are worth the same");
        assert_eq!(choose(&[-3.0, -2.0], 0.1, 5, 6, &[1, 1]).0, [0, 1, 1, 0], "then nobody is left");
        assert_eq!(choose(&[], 5.0, 2, 4, &[]).0, []);
    }

    #[test]
    fn those_that_are_alive_take_the_place_of_new_ones() {
        let rules = rules();
        let crowd = Crowd { least: 3, most: 4, alive: 2 };
        let picks = rules.encounters().choose(&list(&[3.0]), &mut 100.0, crowd, &mut dice([]));
        assert_eq!(picks, [0, 0]);
    }

    #[test]
    fn k2_takes_a_number_by_lot_first_the_single_ones_then_the_guaranteed_then_any() {
        let one = |is_single, guaranteed| Candidate { rating: 1.0, is_single, guaranteed };
        let list = [one(false, 2), one(true, 1), one(false, 0), one(true, 0)];
        let crowd = |least, most| Crowd { least, most, alive: 0 };
        assert_eq!(choose_any(&list, crowd(3, 8), &mut dice([4, 2, 1])), [1, 3, 0, 0, 2, 0]);
        assert_eq!(choose_any(&list, crowd(3, 3), &mut dice([1])), [1, 3, 0]);
        assert_eq!(choose_any(&list[1..2], crowd(4, 4), &mut dice([1])), [0], "a single one doesn't come twice");
    }
}
