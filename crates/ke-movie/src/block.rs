use crate::bits::Bits;
use crate::bundle::Bundle;
use crate::error::Damage;
use crate::tables::COEFFICIENT_PLACES;

/// Entries of a [`Search`] are `4 * coefficient + kind`. The kinds say what a set bit in the stream means for the entry.
///
/// Four coefficients follow, and after them the entry stands for the 16 behind them, as [`TREE_OF_4`].
const FOUR_AND_TREE: u8 = 0;
/// The entry turns into one for its first four coefficients, and the three groups of four behind them get entries.
const TREE_OF_4: u8 = 1;
/// Four coefficients follow.
const FOUR: u8 = 2;
/// The single coefficient follows.
const ONE: u8 = 3;

/// The list of coefficients that may turn out to be different from 0, most likely ones first.
///
/// Coefficients are sent bit by bit, from the highest to the lowest. In each round, a bit for every entry of the list says
/// whether something in it is that large.
struct Search {
    entries: [u8; Self::SIZE],
    start: usize,
    end: usize,
}

impl Search {
    /// Enough for 64 single coefficients in front of the first entries, and all entries that can follow behind them.
    const SIZE: usize = 128;
    const MIDDLE: usize = 64;

    fn new(first: &[u8]) -> Self {
        let mut entries = [0; Self::SIZE];
        let end = Self::MIDDLE + first.len();
        entries[Self::MIDDLE..end].copy_from_slice(first);
        Self { entries, start: Self::MIDDLE, end }
    }

    /// Goes through the list once. `found` gets each coefficient that starts in this round, and may end the search with
    /// an error.
    #[inline(always)]
    fn round<'a, E>(
        &mut self,
        bits: &mut Bits<'a>,
        mut found: impl FnMut(&mut Bits<'a>, u8) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut at = self.start;
        while at < self.end {
            let entry = self.entries[at % Self::SIZE];
            // An entry that was dealt with is 0. No other can be: coefficient 0 is never sent with the others.
            if entry == 0 || !bits.flag() {
                at += 1;
                continue;
            }
            let (coefficient, kind) = (entry / 4, entry % 4);
            match kind {
                TREE_OF_4 => {
                    self.entries[at % Self::SIZE] = 4 * coefficient + FOUR;
                    for group in 1..4 {
                        self.entries[self.end % Self::SIZE] = 4 * (coefficient + 4 * group) + FOUR;
                        self.end += 1;
                    }
                    continue;
                }
                FOUR_AND_TREE => self.entries[at % Self::SIZE] = 4 * (coefficient + 4) + TREE_OF_4,
                _ => {
                    self.entries[at % Self::SIZE] = 0;
                    at += 1;
                }
            }
            if kind == ONE {
                found(bits, coefficient)?;
                continue;
            }
            for coefficient in coefficient..coefficient + 4 {
                if bits.flag() {
                    // Smaller than this round's bit: it comes first in the next one.
                    self.start = (self.start - 1) % Self::SIZE;
                    self.entries[self.start] = 4 * coefficient + ONE;
                } else {
                    found(bits, coefficient)?;
                }
            }
        }
        Ok(())
    }
}

/// Reads the coefficients of a block after the first, which is `mean`, and brings all of them to scale (0x30020c70).
///
/// The result is ready for [`transform`](crate::transform::transform).
pub(crate) fn read_coefficients(bits: &mut Bits<'_>, mean: i16, scales: &[[i32; 64]; 16]) -> [i32; 64] {
    const FIRST: [u8; 6] =
        [4 * 4 + FOUR_AND_TREE, 4 * 24 + FOUR_AND_TREE, 4 * 44 + FOUR_AND_TREE, 4 + ONE, 4 * 2 + ONE, 4 * 3 + ONE];
    let mut coefficients = [0; 64];
    let mut found = [0; 64];
    let mut count = 0;
    let mut search = Search::new(&FIRST);
    for width in (0..bits.read(4)).rev() {
        let done: Result<(), std::convert::Infallible> = search.round(bits, |bits, coefficient| {
            let place = COEFFICIENT_PLACES[usize::from(coefficient % 64)];
            let size = (1 << width | bits.read(width)) as i32;
            coefficients[usize::from(place % 64)] = if bits.flag() { -size } else { size };
            found[count % 64] = place;
            count += 1;
            Ok(())
        });
        let Ok(()) = done;
    }
    let scales = &scales[bits.read(4) as usize % 16];
    let scaled = |value: i32, place: u8| value.wrapping_mul(scales[usize::from(place % 64)]) >> 11;
    for place in &found[..count.min(64)] {
        let value = &mut coefficients[usize::from(place % 64)];
        *value = scaled(*value, *place);
    }
    coefficients[0] = scaled(mean.into(), 0);
    coefficients
}

/// Reads the differences between a block and the part of the picture before that it is made from (0x30021590).
///
/// Unlike coefficients they get their lower bits one by one, for as long as the block has corrections left.
pub(crate) fn read_differences(bits: &mut Bits<'_>) -> [i8; 64] {
    const FIRST: [u8; 4] = [4 * 4 + FOUR_AND_TREE, 4 * 24 + FOUR_AND_TREE, 4 * 44 + FOUR_AND_TREE, FOUR];
    let mut differences = [0_i8; 64];
    let mut found = [0_u8; 64];
    let mut count = 0;
    let mut corrections = bits.read(7) + 1;
    let mut search = Search::new(&FIRST);
    // The error isn't one: it says that no corrections are left.
    let mut spend = || {
        corrections -= 1;
        if corrections == 0 { Err(()) } else { Ok(()) }
    };
    for round in (0..=bits.read(3)).rev() {
        let step = (1_u8 << round) as i8;
        for place in &found[..count] {
            if bits.flag() {
                let difference = &mut differences[usize::from(place % 64)];
                *difference = difference.wrapping_add(if *difference < 0 { step.wrapping_neg() } else { step });
                if spend().is_err() {
                    return differences;
                }
            }
        }
        let done = search.round(bits, |bits, number| {
            let place = COEFFICIENT_PLACES[usize::from(number % 64)];
            differences[usize::from(place % 64)] = if bits.flag() { step.wrapping_neg() } else { step };
            found[count % 64] = place;
            count += 1;
            spend()
        });
        if done.is_err() {
            break;
        }
    }
    differences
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
            assert_eq!(read_coefficients(&mut bits, mean, &INTRA_SCALES), expected, "case {case}: {values:?}");
            assert_eq!(bits.read(3), 0b101, "case {case} ends elsewhere");
        }
    }

    #[test]
    fn differences_come_back_with_all_their_bits() {
        let mut random = noise(2);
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
            assert_eq!(read_differences(&mut bits), expected, "case {cases}: {values:?}");
            assert_eq!(bits.read(3), 0b101, "case {cases} ends elsewhere");
        }
    }
}
