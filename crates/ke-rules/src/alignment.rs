use ke_reflect::Reflect;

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

impl AlignmentGroup {
    /// The group with this number. 0 means every group and is none.
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Neutral, Self::Light, Self::Dark].into_iter().find(|group| *group as i32 == number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_change_after_40_and_at_60() {
        let group = |value| Alignment::new(value).group();
        assert_eq!([group(0), group(40)], [AlignmentGroup::Dark; 2]);
        assert_eq!([group(41), group(59)], [AlignmentGroup::Neutral; 2]);
        assert_eq!([group(60), group(100)], [AlignmentGroup::Light; 2]);
    }

    #[test]
    fn alignment_stays_on_the_scale() {
        assert_eq!(Alignment::NEUTRAL.shifted(-80).value(), 0);
        assert_eq!(Alignment::NEUTRAL.shifted(i32::MAX).value(), 100);
        assert_eq!(Alignment::NEUTRAL.shifted(7).value(), 57);
    }
}
