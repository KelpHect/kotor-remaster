/// What makes a lock of K2 hard to open: K2 0x0061cd50, 0x005f5c40.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockGrade {
    /// How hard the template says that it is, from 0 to 3, or 4 for a number of its own. The game means the four steps to
    /// add 0, 30, 70 and 100 percent of the player's level, but cuts off everything short of a whole: 0, 1 and 2 are alike.
    pub step: u8,
    /// What the template adds to its step.
    pub modifier: i8,
    /// The template's own number.
    pub number: u8,
    /// The level of the player when the lock was first there.
    pub level: u8,
}

impl LockGrade {
    /// How much a roll with the rank in security needs, in a game that is easy (0), normal (1) or hard (2).
    pub fn difficulty(self, game: u8) -> u8 {
        let handicap = match game {
            0 => -5,
            2 => 5,
            _ => 0,
        };
        let level = if self.step == 3 { i32::from(self.level) + 7 } else { 0 };
        if self.step == 4 {
            (i32::from(self.number) + handicap).max(0) as u8
        } else {
            // The original keeps the lowest byte.
            (21 + handicap + level + i32::from(self.modifier)) as u8
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_goes_by_its_step_and_only_the_hardest_grows_with_the_player() {
        let lock = LockGrade { step: 0, modifier: 2, number: 40, level: 9 };
        assert_eq!([0, 1, 2, 3].map(|game| lock.difficulty(game)), [18, 23, 28, 23]);
        assert_eq!([1, 2, 7].map(|step| LockGrade { step, ..lock }.difficulty(1)), [23; 3]);
        assert_eq!(LockGrade { step: 3, ..lock }.difficulty(1), 39);
    }

    #[test]
    fn a_lock_with_a_number_of_its_own_never_gets_easier_than_nothing() {
        let lock = LockGrade { step: 4, modifier: 2, number: 3, level: 9 };
        assert_eq!([0, 1, 2].map(|game| lock.difficulty(game)), [0, 3, 8]);
    }
}
