/// Random numbers as the C library of the original makes them (K1 0x006fc447).
///
/// There, everything draws from one stream. Here every effect has a stream of its own, so none of them changes another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Random {
    state: u32,
}

impl Random {
    /// The stream that `srand` starts with this seed.
    pub(crate) const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// The next number, 0 to 32767.
    pub(crate) fn draw(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.state >> 16 & 0x7fff) as i32
    }

    /// The remainder of the next number. A `limit` below 1 gives 0, where the original would divide by it.
    pub(crate) fn below(&mut self, limit: i32) -> i32 {
        self.draw() % limit.max(1)
    }

    /// Whether the next number is odd. The original draws signs this way.
    pub(crate) fn is_odd(&mut self) -> bool {
        self.draw() & 1 == 1
    }

    /// `number` or its opposite.
    pub(crate) fn signed(&mut self, number: i32) -> i32 {
        if self.is_odd() { -number } else { number }
    }
}

/// Cuts off the fraction of a product, as the original does when it makes a whole number for the remainder of a random one.
///
/// It multiplies in 64 bits, and a product that 32 bits would round up to a whole number stays below it.
pub(crate) fn whole(a: f32, b: f32) -> i32 {
    (f64::from(a) * f64::from(b)) as i32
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
    fn products_are_cut_off_and_not_rounded() {
        assert_eq!([whole(0.7, 100.0), whole(30.0, 100.0), whole(-0.5, 3.0)], [69, 3000, -1]);
        assert_eq!((0.7_f32 * 100.0) as i32, 70, "what 32 bits make of it");
    }

    #[test]
    fn a_limit_of_nothing_gives_nothing() {
        assert_eq!([0, -3, 1].map(|limit| Random::new(1).below(limit)), [0; 3]);
    }
}
