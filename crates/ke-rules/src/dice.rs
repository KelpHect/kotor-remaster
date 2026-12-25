/// The stream of random numbers that the rules draw from.
///
/// The original has one for everything, the `rand` of its C library. A rule here draws exactly as often as the original
/// and in its order; otherwise a replay or a comparison drifts apart.
pub trait Dice {
    /// The next number, 0 to 32767.
    fn draw(&mut self) -> u16;

    /// A number below `limit`, from one draw. With a limit of 0 there is none and nothing is drawn; the original divides
    /// by it.
    fn below(&mut self, limit: u16) -> i32 {
        if limit == 0 { 0 } else { i32::from(self.draw() % limit) }
    }

    /// The sum of `count` dice with `sides` sides, one draw each. K1 0x00550b60.
    fn roll(&mut self, count: u8, sides: u8) -> i32 {
        if sides == 0 { 0 } else { (0..count).map(|_| self.below(sides.into()) + 1).sum() }
    }
}

impl<F: FnMut() -> u16> Dice for F {
    fn draw(&mut self) -> u16 {
        self()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_die_is_the_rest_of_the_division_plus_one() {
        let mut numbers = [0, 5, 6, 32767].into_iter();
        let mut dice = || numbers.next().expect("four draws");
        assert_eq!([dice.roll(1, 6), dice.roll(1, 6), dice.roll(1, 6)], [1, 6, 1]);
        assert_eq!(dice.roll(1, 20), 32767 % 20 + 1);
    }

    #[test]
    fn every_die_draws_once() {
        let mut draws = 0;
        let mut dice = || {
            draws += 1;
            0
        };
        assert_eq!([dice.roll(3, 8), dice.roll(0, 8), dice.roll(5, 0)], [3, 0, 0]);
        assert_eq!(draws, 3, "no dice and dice without sides draw nothing");
    }
}
