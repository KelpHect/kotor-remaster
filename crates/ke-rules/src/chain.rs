use std::cmp::Reverse;

use crate::class::FeatOffer;
use crate::{Feat, FeatId, LevelUp, PowerId, PowerKind, Rules};

/// The screens show feats and powers in chains of up to three that build on each other.
impl Rules {
    /// The feats that `has` lets through, in chains and in the order of the screens. K1 0x006ce370.
    pub fn feat_chains(&self, has: impl Fn(FeatId) -> bool) -> Vec<Vec<FeatId>> {
        self.chains_of_feats(&has, &has)
    }

    /// The chains whose first feat `starts` lets through, with the feats after it for which `goes_on` does. K1 0x006cd960
    /// and 0x006ce570.
    fn chains_of_feats(&self, starts: impl Fn(FeatId) -> bool, goes_on: impl Fn(FeatId) -> bool) -> Vec<Vec<FeatId>> {
        let later: Vec<_> = self.feats().filter(|(id, feat)| !feat.prerequisites.is_empty() && goes_on(*id)).collect();
        let firsts = self.feats().filter(|(id, feat)| feat.prerequisites.is_empty() && starts(*id));
        let chain = |(first, _)| {
            let needing = |count| {
                let is_next = move |feat: &Feat| feat.prerequisites.len() == count && feat.prerequisites[0] == first;
                later.iter().filter(move |(_, feat)| is_next(feat)).map(|(id, _)| *id)
            };
            // Of several second feats the original takes the last one, and of several third ones the first.
            [Some(first), needing(1).next_back(), needing(2).next()].into_iter().flatten().collect()
        };
        firsts.map(chain).collect()
    }

    /// The Force powers that `is_shown` lets through, in chains and in the order of the screens: those that help, passive ones
    /// and those that harm. K1 0x006cd590 and 0x006ce0f0.
    pub fn power_chains(&self, is_shown: impl Fn(PowerId) -> bool) -> Vec<Vec<PowerId>> {
        let powers = self.powers().filter(|(id, power)| power.kind == PowerKind::Force && is_shown(*id));
        let mut powers: Vec<_> = powers.filter_map(|(id, power)| Some((power.chain?, id))).collect();
        powers.sort_by_key(|(place, _)| (place.step, Reverse(place.purpose), place.line));
        let firsts = powers.iter().filter(|(place, _)| place.step == 0);
        let chain = |(first, id): &(ChainPlace, PowerId)| {
            let step = |step| {
                let wanted = ChainPlace { step, ..*first };
                powers.iter().find(|(place, _)| *place == wanted).map(|(_, id)| *id)
            };
            [Some(*id), step(1), step(2)].into_iter().flatten().collect()
        };
        firsts.map(chain).collect()
    }
}

impl Rules {
    /// What a slot of the display offers of these powers: of each line with this purpose the strongest, by the number of the
    /// line. K1 0x0064a870, K2 0x008495c0.
    pub fn strongest_powers(&self, powers: impl IntoIterator<Item = PowerId>, purpose: Purpose) -> Vec<PowerId> {
        let mut found: Vec<(ChainPlace, PowerId)> = Vec::new();
        for id in powers {
            let place = self.power(id).and_then(|power| power.chain).filter(|place| place.purpose == purpose);
            let Some(place) = place else { continue };
            // K2 has lines that go on in the next one.
            let goes_on = |line: i32| self.profile.continued_lines.contains(&line) && line + 1 == place.line;
            match found.iter().position(|(other, _)| goes_on(other.line) || other.line >= place.line) {
                None => found.push((place, id)),
                Some(at) if found[at].0.line > place.line => found.insert(at, (place, id)),
                Some(at) if goes_on(found[at].0.line) || found[at].0.step < place.step => found[at] = (place, id),
                Some(_) => {}
            }
        }
        found.into_iter().map(|(_, id)| id).collect()
    }
}

/// Where a power stands among the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChainPlace {
    pub purpose: Purpose,
    /// The number of the chain among those with the same purpose.
    pub line: i32,
    /// How many powers come before it in the chain.
    pub step: i32,
}

/// What a power is for. K1 0x0059ba20.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Purpose {
    Harming,
    Passive,
    Helping,
}

impl LevelUp<'_> {
    /// The feats that the character has or can have some day in this class, in chains and in the order of the screens. K1
    /// 0x006ce570.
    pub fn feat_chains(&self) -> Vec<Vec<FeatId>> {
        let has = |feat| self.sheet().feats.contains(&feat);
        let offer = |feat| self.class().feat(feat).map(|entry| entry.offer);
        let starts = |feat| match offer(feat) {
            Some(FeatOffer::Granted(_)) => has(feat),
            Some(FeatOffer::Normal | FeatOffer::NormalOrBonus) => true,
            Some(FeatOffer::Bonus) | None => false,
        };
        self.rules().chains_of_feats(starts, |feat| has(feat) || offer(feat).is_some())
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{rules, sheet};
    use crate::{FeatId, LevelUp, PowerId};

    fn numbers(chains: Vec<Vec<FeatId>>) -> Vec<Vec<u16>> {
        chains.into_iter().map(|chain| chain.into_iter().map(|feat| feat.0).collect()).collect()
    }

    #[test]
    fn feats_stand_behind_those_they_need() {
        let rules = rules();
        assert_eq!(numbers(rules.feat_chains(|_| true)), [vec![1, 2, 3], vec![4]]);
        assert_eq!(numbers(rules.feat_chains(|feat| feat.0 < 3)), [[1, 2]]);
        assert!(rules.feat_chains(|feat| feat.0 == 2).is_empty(), "a chain is shown from its first feat on");
    }

    #[test]
    fn a_new_level_shows_what_the_class_has_to_offer() {
        let rules = rules();
        let chains =
            |class, level| numbers(LevelUp::new(&rules, &sheet(class, level), None).expect("a level").feat_chains());
        assert!(chains(0, 2).is_empty(), "the first feat came with a level that this character never had");
        let mut fighter = sheet(0, 1);
        fighter.feats = vec![FeatId(1), FeatId(4)];
        let level = LevelUp::new(&rules, &fighter, None).expect("a level");
        assert_eq!(numbers(level.feat_chains()), [[1, 2, 3]], "the class can't have the other one");
        assert_eq!(chains(3, 1), [[4]], "it came with this level");
    }

    #[test]
    fn helping_powers_come_first_and_chains_by_their_number() {
        let rules = rules();
        let chains = |shown: &[u16]| -> Vec<Vec<u16>> {
            let chains = rules.power_chains(|power| shown.contains(&power.0));
            chains.into_iter().map(|chain| chain.into_iter().map(|PowerId(power)| power).collect()).collect()
        };
        assert_eq!(chains(&[0, 1, 2, 3, 4, 5]), [vec![1, 2], vec![5], vec![3]]);
        assert_eq!(chains(&[1, 3]), [[1], [3]]);
        assert_eq!(chains(&[2]), [] as [Vec<u16>; 0]);
    }
}
