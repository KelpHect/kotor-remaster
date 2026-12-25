/// Numbers that look like chance, as the C library of the original makes them.
#[derive(Clone, Debug)]
pub(crate) struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// The next number, from 0 to 32767.
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        self.0 >> 16 & 0x7fff
    }

    /// A number from 0 to more than a thousand million.
    pub fn wide(&mut self) -> u32 {
        self.next() << 15 | self.next()
    }

    /// A number below `end`, or 0 when there is none.
    pub fn below(&mut self, end: u32) -> u32 {
        if end == 0 { 0 } else { self.next() % end }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_the_numbers_of_the_c_library() {
        let mut random = Random::new(1);
        assert_eq!([(); 5].map(|()| random.next()), [41, 18467, 6334, 26500, 19169]);
        assert_eq!(random.below(0), 0);
        assert!((0..1000).all(|_| random.below(7) < 7));
    }
}
