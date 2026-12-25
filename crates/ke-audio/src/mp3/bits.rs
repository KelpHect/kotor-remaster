/// Reads numbers bit by bit, the highest bit first. After the end come zeros.
#[derive(Clone, Debug)]
pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    /// Counted in bits.
    place: usize,
}

impl<'a> Bits<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, place: 0 }
    }

    /// How many bits were passed.
    pub fn place(&self) -> usize {
        self.place
    }

    /// Goes on at this bit.
    pub fn go_to(&mut self, place: usize) {
        self.place = place;
    }

    pub fn skip(&mut self, count: u32) {
        self.place += count as usize;
    }

    /// The next `count` bits, 32 at most, without passing them.
    pub fn peek(&self, count: u32) -> u32 {
        let rest = self.bytes.get(self.place / 8..).unwrap_or_default();
        let word = rest.first_chunk().copied().unwrap_or_else(|| {
            let mut last = [0; 8];
            last[..rest.len()].copy_from_slice(rest);
            last
        });
        let next = (u64::from_be_bytes(word) << (self.place % 8) >> 32) as u32;
        next.checked_shr(32 - count).unwrap_or(0)
    }

    pub fn take(&mut self, count: u32) -> u32 {
        let value = self.peek(count);
        self.skip(count);
        value
    }

    pub fn flag(&mut self) -> bool {
        self.take(1) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crosses_bytes_and_gives_zeros_after_the_end() {
        let mut bits = Bits::new(&[0b1010_0111, 0b1000_0001, 0xff]);
        assert_eq!((bits.take(3), bits.take(0), bits.take(7)), (0b101, 0, 0b001_1110));
        assert_eq!((bits.place(), bits.peek(32)), (10, 0b0000_0111_1111_1100_0000_0000_0000_0000));
        bits.go_to(23);
        assert!(bits.flag());
        assert!(!bits.flag());
        bits.go_to(1000);
        assert_eq!(bits.take(32), 0);
    }
}
