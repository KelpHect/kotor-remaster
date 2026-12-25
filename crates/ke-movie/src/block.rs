use crate::bits::Bits;
use crate::bundle::Bundle;
use crate::error::Damage;
use crate::tables::COEFFICIENT_PLACES;

/// Entries of a [`List`] are `4 * coefficient + kind`. The kinds say what a set bit in the stream means for the entry.
///
/// Four coefficients follow, and after them the entry stands for the 16 behind them, as [`TREE_OF_4`].
const FOUR_AND_TREE: u8 = 0;
/// The entry turns into one for its first four coefficients, and the three groups of four behind them get entries.
const TREE_OF_4: u8 = 1;
/// Four coefficients follow.
const FOUR: u8 = 2;
/// The single coefficient follows.
const ONE: u8 = 3;

/// How many bits are left of those that were filled in, when an entry was found that is large enough.
const FILLED_FOR_FOUND: u32 = Bits::FILLED - List::AT_ONCE as u32 - 1;

/// Reads the coefficients of blocks. They are sent bit by bit, from the highest to the lowest: in each round, a bit for
/// every entry of a list says whether something in it is that large.
///
/// The memory for the lists is used again for every block.
#[derive(Debug)]
pub(crate) struct Search {
    lists: [List; 2],
}

/// The coefficients that nothing is known of yet, most likely ones first.
#[derive(Debug)]
struct List {
    /// A place is a `u8`, and up to [`AT_ONCE`](Self::AT_ONCE) entries are moved together.
    entries: [u8; 256 + Self::AT_ONCE],
    start: u8,
    end: u8,
}

/// What is done with a coefficient that turns out to be large enough. At least [`FILLED_FOR_FOUND`] bits are filled in for
/// it. The functions return false when nothing follows any more.
trait Found {
    /// Reads coefficient `number`.
    fn one(&mut self, bits: &mut Bits<'_>, number: u8) -> bool;

    /// Reads four coefficients from `first` on. Those that are smaller go to the front of `later`.
    fn four(&mut self, bits: &mut Bits<'_>, first: u8, later: &mut List) -> bool;
}

/// Coefficients that have all their bits at once.
struct Coefficients {
    values: [i32; 64],
    /// The places of those that aren't 0.
    found: [u8; 64],
    count: usize,
    /// How many bits follow the highest one.
    width: u32,
}

/// Differences that get their lower bits one by one, for as long as the block has corrections left.
struct Differences {
    values: [i8; 64],
    found: [u8; 64],
    count: usize,
    corrections: u32,
    step: i8,
}

impl List {
    const AT_ONCE: usize = 8;
    /// Room for 64 single coefficients in front, and for all entries that can follow behind.
    const MIDDLE: u8 = 64;

    fn new() -> Self {
        Self { entries: [0; 256 + Self::AT_ONCE], start: Self::MIDDLE, end: Self::MIDDLE }
    }

    fn set(&mut self, first: &[u8]) {
        self.entries[usize::from(Self::MIDDLE)..][..first.len()].copy_from_slice(first);
        (self.start, self.end) = (Self::MIDDLE, Self::MIDDLE + first.len() as u8);
    }

    /// The entries from `at` on.
    #[inline(always)]
    fn entries_at(&mut self, at: u8) -> &mut [u8; Self::AT_ONCE] {
        self.entries[usize::from(at)..].first_chunk_mut().expect("the list is longer than its places")
    }
}

/// Goes through `list` once. Entries that are still open afterwards go to `later`.
#[inline(always)]
fn round(list: &mut List, later: &mut List, bits: &mut Bits<'_>, found: &mut impl Found) -> bool {
    const AT_ONCE: u32 = List::AT_ONCE as u32;
    later.set(&[]);
    let mut at = list.start;
    loop {
        bits.fill();
        // A run of zeros passes that many entries.
        let zeros = (bits.peek() as u32 | 1 << AT_ONCE).trailing_zeros();
        let left = u32::from(list.end - at);
        let passed = zeros.min(left);
        *later.entries_at(later.end) = *list.entries_at(at);
        later.end += passed as u8;
        at += passed as u8;
        if zeros >= left {
            bits.skip(left);
            return true;
        }
        if zeros == AT_ONCE {
            bits.skip(AT_ONCE);
            continue;
        }
        bits.skip(zeros + 1);
        let entry = &mut list.entries[usize::from(at)];
        let (number, kind) = (*entry / 4, *entry % 4);
        let goes_on = match kind {
            TREE_OF_4 => {
                *entry = 4 * number + FOUR;
                for group in 1..4 {
                    list.entries[usize::from(list.end)] = 4 * (number + 4 * group) + FOUR;
                    list.end += 1;
                }
                true
            }
            ONE => {
                at += 1;
                found.one(bits, number)
            }
            _ => {
                // The entry stands for the coefficients behind these four now. A `FOUR` is finished, and what its entry
                // turns into doesn't matter.
                *entry = entry.wrapping_add(4 * 4 + TREE_OF_4 - FOUR_AND_TREE);
                at += u8::from(kind == FOUR);
                found.four(bits, number, later)
            }
        };
        if !goes_on {
            return false;
        }
    }
}

impl Search {
    pub(crate) fn new() -> Self {
        Self { lists: [List::new(), List::new()] }
    }

    /// Reads the coefficients of a block after the first, which is `mean`, and brings all of them to scale (0x30020c70).
    ///
    /// The result is ready for [`transform`](crate::transform::transform).
    pub(crate) fn coefficients(&mut self, bits: &mut Bits<'_>, mean: i16, scales: &[[i32; 64]; 16]) -> [i32; 64] {
        const FIRST: [u8; 6] =
            [4 * 4 + FOUR_AND_TREE, 4 * 24 + FOUR_AND_TREE, 4 * 44 + FOUR_AND_TREE, 4 + ONE, 4 * 2 + ONE, 4 * 3 + ONE];
        // A copy, so that it can stay in registers.
        let mut local = bits.clone();
        let mut all = Coefficients { values: [0; 64], found: [0; 64], count: 0, width: 0 };
        let [list, later] = &mut self.lists;
        let (mut list, mut later) = (list, later);
        list.set(&FIRST);
        for width in (0..local.read(4)).rev() {
            all.width = width;
            round(list, later, &mut local, &mut all);
            std::mem::swap(&mut list, &mut later);
        }
        let scales = &scales[local.read(4) as usize % 16];
        *bits = local;
        let scaled = |value: i32, place: u8| value.wrapping_mul(scales[usize::from(place % 64)]) >> 11;
        for place in &all.found[..all.count.min(64)] {
            let value = &mut all.values[usize::from(place % 64)];
            *value = scaled(*value, *place);
        }
        all.values[0] = scaled(mean.into(), 0);
        all.values
    }

    /// Reads the differences between a block and the part of the picture before that it is made from (0x30021590).
    pub(crate) fn differences(&mut self, bits: &mut Bits<'_>) -> [i8; 64] {
        const FIRST: [u8; 4] = [4 * 4 + FOUR_AND_TREE, 4 * 24 + FOUR_AND_TREE, 4 * 44 + FOUR_AND_TREE, FOUR];
        let mut local = bits.clone();
        let corrections = local.read(7) + 1;
        let mut all = Differences { values: [0; 64], found: [0; 64], count: 0, corrections, step: 0 };
        let [list, later] = &mut self.lists;
        let (mut list, mut later) = (list, later);
        list.set(&FIRST);
        let highest = local.read(3);
        all.step = (1_u8 << highest) as i8;
        for _ in 0..=highest {
            if !all.correct(&mut local) || !round(list, later, &mut local, &mut all) {
                break;
            }
            std::mem::swap(&mut list, &mut later);
            // The original halves a signed byte (0x30021a44). 128 is -128 there, so all steps after it are negative too.
            // The version of K2 does the same. FFmpeg doesn't, and has 24 wrong samples in movies 43, 56 and 56b of K1.
            all.step >>= 1;
        }
        *bits = local;
        all.values
    }
}

impl Found for Coefficients {
    #[inline(always)]
    fn one(&mut self, bits: &mut Bits<'_>, number: u8) -> bool {
        let lower = bits.take(self.width + 1);
        self.put(number, lower, true);
        true
    }

    #[inline(always)]
    fn four(&mut self, bits: &mut Bits<'_>, first: u8, later: &mut List) -> bool {
        // Only very large coefficients have so many lower bits.
        let is_wide = 4 * (self.width + 2) > FILLED_FOR_FOUND;
        for number in first..first + 4 {
            if is_wide {
                bits.fill();
            }
            // A set bit says that the coefficient is smaller. After any other its lower bits follow. Which one it is can't
            // be foreseen, so both are done here and one of them has no effect.
            let next = bits.peek() as u32;
            let is_smaller = next & 1 != 0;
            self.put(number, next >> 1 & ((2 << self.width) - 1), !is_smaller);
            later.entries[usize::from(later.start.wrapping_sub(1))] = 4 * number + ONE;
            later.start -= u8::from(is_smaller);
            bits.skip(if is_smaller { 1 } else { self.width + 2 });
        }
        true
    }
}

impl Coefficients {
    /// Stores coefficient `number` with its lower bits and the sign above them, if `is_found`.
    #[inline(always)]
    fn put(&mut self, number: u8, lower: u32, is_found: bool) {
        let place = COEFFICIENT_PLACES[usize::from(number % 64)];
        let size = (lower | 1 << self.width) as i32;
        let value = if lower >> self.width != 0 { -size } else { size };
        self.values[usize::from(place % 64)] = if is_found { value } else { 0 };
        self.found[self.count % 64] = place;
        self.count += usize::from(is_found);
    }
}

impl Differences {
    /// Reads the next bit of every difference that is known already.
    fn correct(&mut self, bits: &mut Bits<'_>) -> bool {
        for place in &self.found[..self.count.min(64)] {
            if bits.flag() {
                let value = &mut self.values[usize::from(place % 64)];
                *value = value.wrapping_add(if *value < 0 { self.step.wrapping_neg() } else { self.step });
                self.corrections -= 1;
                if self.corrections == 0 {
                    return false;
                }
            }
        }
        true
    }
}

impl Found for Differences {
    #[inline(always)]
    fn one(&mut self, bits: &mut Bits<'_>, number: u8) -> bool {
        let place = COEFFICIENT_PLACES[usize::from(number % 64)];
        self.values[usize::from(place % 64)] = if bits.flag() { self.step.wrapping_neg() } else { self.step };
        self.found[self.count % 64] = place;
        self.count += 1;
        self.corrections -= 1;
        self.corrections > 0
    }

    #[inline(always)]
    fn four(&mut self, bits: &mut Bits<'_>, first: u8, later: &mut List) -> bool {
        for number in first..first + 4 {
            if bits.flag() {
                later.start -= 1;
                later.entries[usize::from(later.start)] = 4 * number + ONE;
            } else if !self.one(bits, number) {
                return false;
            }
        }
        true
    }
}

/// Fills a block with runs of colours along `path` (0x3001d3b0).
pub(crate) fn fill_along_path(
    bits: &mut Bits<'_>,
    path: &[u8; 64],
    runs: &mut Bundle<u8>,
    colours: &mut Bundle<u8>,
) -> Result<[u8; 64], Damage> {
    let mut block = [0; 64];
    let mut rest = path.as_slice();
    // A single pixel at the end needs no run.
    while rest.len() > 1 {
        let same = bits.flag();
        let run = usize::from(runs.take()?) + 1;
        let (places, after) = rest.split_at_checked(run).ok_or("a run of colours is longer than its block")?;
        let colours = colours.take_many(if same { 1 } else { run })?;
        for (place, colour) in places.iter().zip(colours.iter().cycle()) {
            block[usize::from(place % 64)] = *colour;
        }
        rest = after;
    }
    if let [place] = rest {
        block[usize::from(place % 64)] = colours.take()?;
    }
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::INTRA_SCALES;
    use crate::testing::{BitWriter, noise, write_coefficients, write_differences};

    /// Up to 63 values with up to `width` bits, in the places behind the first.
    fn some_values(random: &mut impl FnMut(u32) -> u32, width: u32) -> [i32; 64] {
        let mut values = [0; 64];
        for _ in 0..random(64) {
            let width = 1 + random(width);
            let size = random(1 << width) as i32;
            values[1 + random(63) as usize] = if random(2) == 0 { size } else { -size };
        }
        values
    }

    #[test]
    fn coefficients_come_back_in_their_places_and_scales() {
        let mut random = noise(1);
        let mut search = Search::new();
        for case in 0..2000 {
            let values = some_values(&mut random, 14);
            let (mean, level) = (random(4096) as i16 - 2048, random(16));
            let mut stream = BitWriter::default();
            write_coefficients(&mut stream, &values, level);
            stream.put(0b101, 3);

            let mut expected = [0; 64];
            for (number, place) in COEFFICIENT_PLACES.iter().enumerate() {
                let value = if number == 0 { mean.into() } else { values[number] };
                let scale = INTRA_SCALES[level as usize][usize::from(*place)];
                expected[usize::from(*place)] = value.wrapping_mul(scale) >> 11;
            }
            let mut bits = Bits::new(&stream.bytes);
            assert_eq!(search.coefficients(&mut bits, mean, &INTRA_SCALES), expected, "case {case}: {values:?}");
            assert_eq!(bits.read(3), 0b101, "case {case} ends elsewhere");
        }
    }

    #[test]
    fn differences_come_back_with_all_their_bits() {
        let mut random = noise(2);
        let mut search = Search::new();
        let mut cases = 0;
        while cases < 2000 {
            let mut values = some_values(&mut random, 6);
            values[0] = random(63) as i32 - 31;
            let bits_set: u32 = values.iter().map(|value| value.unsigned_abs().count_ones()).sum();
            if !(1..=128).contains(&bits_set) {
                continue;
            }
            cases += 1;
            let mut stream = BitWriter::default();
            write_differences(&mut stream, &values);
            stream.put(0b101, 3);

            let mut expected = [0; 64];
            for (value, place) in values.iter().zip(COEFFICIENT_PLACES) {
                expected[usize::from(place)] = *value as i8;
            }
            let mut bits = Bits::new(&stream.bytes);
            assert_eq!(search.differences(&mut bits), expected, "case {cases}: {values:?}");
            assert_eq!(bits.read(3), 0b101, "case {cases} ends elsewhere");
        }
    }

    #[test]
    fn steps_after_128_are_negative() {
        let mut values = [0; 64];
        values[..4].copy_from_slice(&[128, 64, -32, 16]);
        let mut stream = BitWriter::default();
        write_differences(&mut stream, &values);
        let differences = Search::new().differences(&mut Bits::new(&stream.bytes));
        assert_eq!(COEFFICIENT_PLACES[..4], [0, 1, 8, 9]);
        assert_eq!([0, 1, 8, 9].map(|place| differences[place]), [-128, -64, 32, -16]);
    }
}
