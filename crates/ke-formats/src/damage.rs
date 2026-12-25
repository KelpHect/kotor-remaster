//! Feeds a reader cut-off and damaged copies of a small made-up file, for the tests of the formats.

/// SplitMix64: the same numbers in every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }
}

/// Reads 20,000 damaged copies of a file. The reader may refuse them or make something of them, but it must not panic,
/// hang, or make a lot out of a little: `read` returns about how many bytes the result takes, when there is one.
pub(crate) fn damage(original: &[u8], read: impl Fn(&[u8]) -> Option<usize>) {
    let check = |bytes: &[u8]| {
        let size = read(bytes).unwrap_or(0);
        assert!(size <= 64 * bytes.len() + 4096, "{} bytes became {size}", bytes.len());
    };
    assert!(read(original).is_some_and(|size| size > 0), "the undamaged file is read");
    let step = original.len().div_ceil(20_000);
    (0..original.len()).step_by(step).for_each(|length| check(&original[..length]));
    let mut random = Random(1);
    for _ in 0..20_000 {
        // Large files get most of their damage at the start, where the sizes are.
        let reach = if random.below(2) == 0 { original.len().min(256) } else { original.len() };
        let mut bytes = original.to_vec();
        for _ in 0..=random.below(3) {
            let place = random.below(reach).min(bytes.len() - 1);
            match random.below(4) {
                0 => bytes[place] = random.next() as u8,
                1 => bytes[place] ^= 1 << random.below(8),
                2 => {
                    let size = bytes.len() as u32;
                    let extremes = [0, 1, 2, 0xff, 0xffff, 0x7fff_ffff, 0x8000_0000, 0xffff_fffc, 0xffff_ffff, size];
                    let number = extremes[random.below(extremes.len())].to_le_bytes();
                    bytes.iter_mut().skip(place / 4 * 4).zip(number).for_each(|(byte, new)| *byte = new);
                }
                _ => bytes.truncate(place.max(1)),
            }
        }
        check(&bytes);
    }
}
