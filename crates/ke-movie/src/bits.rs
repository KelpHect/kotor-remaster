/// Reads bits, the lowest of each byte first.
///
/// Behind the end it goes on with zeros, so that the inner loops need no check. Whoever reads has to ask
/// [`is_past_end`](Self::is_past_end) before trusting the values.
#[derive(Clone, Debug)]
pub(crate) struct Bits<'a> {
    bytes: &'a [u8],
    /// The byte that goes into the cache next. Runs on behind the end.
    next: usize,
    /// Bits that were loaded and not read yet, the next one lowest.
    cache: u64,
    /// How many of them.
    cached: u32,
}

impl<'a> Bits<'a> {
    /// How many bits [`fill`](Self::fill) makes available.
    pub(crate) const FILLED: u32 = 56;

    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, next: 0, cache: 0, cached: 0 }
    }

    /// Makes at least [`FILLED`](Self::FILLED) bits available to [`peek`](Self::peek) and [`take`](Self::take).
    #[inline(always)]
    pub(crate) fn fill(&mut self) {
        let loaded = match self.bytes.get(self.next..).and_then(|rest| rest.first_chunk()) {
            Some(bytes) => u64::from_le_bytes(*bytes),
            None => last_bytes(self.bytes, self.next),
        };
        // Bits above `cached` may be there from the load before; they are the same ones.
        self.cache |= loaded << self.cached;
        self.next += ((63 - self.cached) / 8) as usize;
        self.cached |= Self::FILLED;
    }

    /// The bits that come next. Only as many of them are certain as were filled in and not taken.
    #[inline(always)]
    pub(crate) fn peek(&self) -> u64 {
        self.cache
    }

    /// The next `count` of the bits that were filled in.
    #[inline(always)]
    pub(crate) fn take(&mut self, count: u32) -> u32 {
        let value = self.cache & ((1 << count) - 1);
        self.skip(count);
        value as u32
    }

    /// Goes past `count` of the bits that were filled in.
    #[inline(always)]
    pub(crate) fn skip(&mut self, count: u32) {
        self.cache >>= count;
        self.cached -= count;
    }

    /// The next `count` bits, 32 at most.
    #[inline]
    pub(crate) fn read(&mut self, count: u32) -> u32 {
        self.fill();
        self.take(count)
    }

    /// The next bit.
    #[inline]
    pub(crate) fn flag(&mut self) -> bool {
        self.read(1) != 0
    }

    /// How many bits were read.
    pub(crate) fn position(&self) -> usize {
        self.next * 8 - self.cached as usize
    }

    /// The first byte behind the 32-bit words that were read from. The parts of a packet start at such places.
    pub(crate) fn next_word(&self) -> usize {
        self.position().div_ceil(32) * 4
    }

    /// Whether more bits were read than there are.
    pub(crate) fn is_past_end(&self) -> bool {
        self.position() > self.bytes.len() * 8
    }
}

/// The bytes from `next` on, where fewer than 8 are left. Doesn't get the reader itself, so that its cache can stay in a
/// register.
#[cold]
fn last_bytes(bytes: &[u8], next: usize) -> u64 {
    let rest = bytes.get(next..).unwrap_or_default();
    rest.iter().rev().fold(0, |loaded, byte| loaded << 8 | u64::from(*byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lowest_bit_comes_first() {
        let mut bits = Bits::new(&[0b1010_0110, 0xff, 0x01]);
        assert_eq!([bits.read(1), bits.read(2), bits.read(5)], [0, 0b11, 0b10100]);
        assert_eq!(bits.read(12), 0x1ff, "a value may lie in two bytes");
        assert_eq!((bits.position(), bits.next_word()), (20, 4));
    }

    #[test]
    fn every_length_of_input_reads_to_its_last_bit_and_then_zeros() {
        let bytes: Vec<u8> = (1..=40).map(|i: u8| i.wrapping_mul(37)).collect();
        for length in 0..=bytes.len() {
            for width in 1..=32 {
                let mut bits = Bits::new(&bytes[..length]);
                let mut expected = bytes[..length].iter().flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1));
                for read in 1..=(length * 8 + 100).div_ceil(width) {
                    let value = (0..width).fold(0, |value, bit| value | u32::from(expected.next().unwrap_or(0)) << bit);
                    assert_eq!(bits.read(width as u32), value, "read {read} of {width} bits from {length} bytes");
                    assert_eq!(bits.position(), read * width);
                    assert_eq!(bits.is_past_end(), read * width > length * 8);
                }
            }
        }
    }
}
