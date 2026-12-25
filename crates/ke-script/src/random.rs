use ke_reflect::Reflect;

/// The original's stream of random numbers: `rand` of its C library (K1 0x006fc447).
///
/// Dice, `Random`, combat and everything else draw from the same stream, so the order of the draws matters.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Random {
    state: u32,
}

impl Random {
    /// The stream that `srand` starts with this seed.
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// The next number, 0 to 32767.
    pub const fn draw(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.state >> 16 & 0x7fff) as i32
    }

    /// What the script action `Random` gives: a number from 0 to just below `limit`, or just above a negative one.
    /// Limits past 32768 are never reached. 0 gives 0 without a draw (K1 0x005419d0).
    pub fn below(&mut self, limit: i32) -> i32 {
        if limit == 0 {
            return 0;
        }
        let number = self.draw() % limit;
        if limit < 0 { -number } else { number }
    }

    /// The sum of dice with `sides` sides, one draw each, as `d6` and its kin throw them: at least one die, and of a
    /// larger number only the lowest eight bits count, so that 256 dice are none (K1 0x005420b0, 0x00550b60).
    pub fn dice(&mut self, count: i32, sides: u8) -> i32 {
        let sides = i32::from(sides.max(1));
        (0..count.max(1) as u8).map(|_| self.draw() % sides + 1).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_those_of_the_c_library() {
        let mut random = Random::new(1);
        assert_eq!([(); 5].map(|()| random.draw()), [41, 18467, 6334, 26500, 19169]);
    }

    #[test]
    fn a_limit_gives_its_sign() {
        assert_eq!([100, 10, 1, -100, 0].map(|limit| Random::new(1).below(limit)), [41, 1, 0, -41, 0]);
        let mut random = Random::new(1);
        random.below(0);
        assert_eq!(random, Random::new(1), "0 draws nothing");
    }

    #[test]
    fn dice_are_counted_in_eight_bits() {
        let roll = |count| Random::new(1).dice(count, 6);
        assert_eq!([1, 2, 0, -4, 257].map(roll), [6, 12, 6, 6, 6]);
        assert_eq!((roll(255), roll(256)), (935, 0));
    }
}
