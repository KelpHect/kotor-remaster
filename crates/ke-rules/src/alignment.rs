use ke_reflect::Reflect;

use crate::{ClassId, Creature, FeatId};

/// Where someone stands between the dark side, 0, and the light side, 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct Alignment(u8);

/// The three groups that items and effects tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignmentGroup {
    Neutral = 1,
    Light = 2,
    Dark = 3,
}

impl Alignment {
    /// In the middle, where a new character starts.
    pub const NEUTRAL: Self = Self(50);

    /// The alignment `value`, kept between 0 and 100.
    pub fn new(value: i32) -> Self {
        Self(value.clamp(0, 100) as u8)
    }

    /// 0 to 100.
    pub fn value(self) -> i32 {
        self.0.into()
    }

    /// Moved by `amount`, towards the light side when it is positive. K1 0x005ae610.
    #[must_use]
    pub fn shifted(self, amount: i32) -> Self {
        Self::new(self.value().saturating_add(amount))
    }

    /// Where a companion of K2 stands who has this alignment of its own, beside a player with the alignment `player`.
    /// `influence` is what the player means to it, from 0 to 100: above 50 it comes closer, below that it goes the other way.
    /// `example` is how strong an example the player sets, from 0 to 5. K2 0x0056ae40.
    #[must_use]
    pub fn beside(self, player: Self, influence: i32, example: u8) -> Self {
        let own = self.value();
        let strength = (f64::from(example) * f64::from(0.2_f32) + 1.0) as f32;
        let bond = (f64::from(influence.clamp(0, 100) - 50) * f64::from(strength) / 50.0) as f32;
        let side = (f64::from(player.value() - 50) / 50.0) as f32;
        let pull = side * bond;
        let result = if pull > 0.0 {
            f64::from(own) + f64::from(100 - own) * f64::from(pull)
        } else {
            f64::from(own) * (f64::from(pull) + 1.0)
        };
        Self::new(result as f32 as i32)
    }

    /// Dark up to 40, light from 60. K1 0x005a5110.
    pub fn group(self) -> AlignmentGroup {
        match self.0 {
            0..=40 => AlignmentGroup::Dark,
            41..=59 => AlignmentGroup::Neutral,
            60.. => AlignmentGroup::Light,
        }
    }
}

impl Default for Alignment {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl Creature<'_> {
    /// How strong an example it sets to its companions in K2, from 0 to 5: a dark Sith Lord or a light Jedi Master who has
    /// learned that, by the levels in this class. K2 0x0056ae40.
    pub fn example(&self) -> u8 {
        let group = self.sheet.alignment.group();
        let class = if self.has_feat(FeatId::DARK_SIDE_CORRUPTION) {
            (group == AlignmentGroup::Dark).then_some(ClassId::SITH_LORD)
        } else {
            let enlightens = self.has_feat(FeatId::LIGHT_SIDE_ENLIGHTENMENT) && group == AlignmentGroup::Light;
            enlightens.then_some(ClassId::JEDI_MASTER)
        };
        let level = self.sheet.classes.iter().find(|entry| Some(entry.class) == class).map_or(0, |entry| entry.level);
        match level {
            0 => 0,
            1..=6 => 1,
            7..=10 => 2,
            11..=14 => 3,
            15..=18 => 4,
            19.. => 5,
        }
    }
}

impl AlignmentGroup {
    /// The group with this number. 0 means every group and is none.
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Neutral, Self::Light, Self::Dark].into_iter().find(|group| *group as i32 == number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, sheet};
    use crate::{ClassLevels, Equipment};

    #[test]
    fn groups_change_after_40_and_at_60() {
        let group = |value| Alignment::new(value).group();
        assert_eq!([group(0), group(40)], [AlignmentGroup::Dark; 2]);
        assert_eq!([group(41), group(59)], [AlignmentGroup::Neutral; 2]);
        assert_eq!([group(60), group(100)], [AlignmentGroup::Light; 2]);
    }

    #[test]
    fn influence_decides_which_way_a_companion_goes() {
        let beside = |own, player, influence, example| {
            Alignment::new(own).beside(Alignment::new(player), influence, example).value()
        };
        assert_eq!([beside(30, 50, 100, 0), beside(30, 90, 50, 0)], [30, 30], "nothing pulls");
        assert_eq!([beside(30, 100, 100, 0), beside(30, 90, 75, 0)], [100, 58]);
        assert_eq!([beside(30, 0, 100, 0), beside(30, 10, 75, 0)], [0, 18], "a friend becomes dark with the player");
        assert_eq!([beside(30, 100, 0, 0), beside(30, 0, 0, 0)], [0, 100], "somebody who hates the player does not");
        assert_eq!([beside(50, 80, 70, 0), beside(50, 80, 70, 5), beside(50, 100, 90, 5)], [62, 74, 100]);
    }

    #[test]
    fn a_master_sets_an_example() {
        let (rules, nothing) = (k2_rules(), Equipment::default());
        let example = |feat, class, level, alignment| {
            let mut sheet = sheet(0, 1);
            sheet.classes.push(ClassLevels { class, level, drained: 0, powers: vec![] });
            (sheet.feats, sheet.alignment) = (vec![feat], Alignment::new(alignment));
            creature(&rules, &sheet, &nothing, &[]).example()
        };
        let sith = |level, alignment| example(FeatId::DARK_SIDE_CORRUPTION, ClassId::SITH_LORD, level, alignment);
        assert_eq!([1, 6, 7, 11, 15, 19].map(|level| sith(level, 40)), [1, 1, 2, 3, 4, 5]);
        assert_eq!([sith(19, 41), example(FeatId::DARK_SIDE_CORRUPTION, ClassId::JEDI_MASTER, 7, 0)], [0, 0]);
        let master = |alignment| example(FeatId::LIGHT_SIDE_ENLIGHTENMENT, ClassId::JEDI_MASTER, 7, alignment);
        assert_eq!([master(60), master(59)], [2, 0]);
    }

    #[test]
    fn alignment_stays_on_the_scale() {
        assert_eq!(Alignment::NEUTRAL.shifted(-80).value(), 0);
        assert_eq!(Alignment::NEUTRAL.shifted(i32::MAX).value(), 100);
        assert_eq!(Alignment::NEUTRAL.shifted(7).value(), 57);
    }
}
