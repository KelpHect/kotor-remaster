use std::sync::LazyLock;

use super::bits::Bits;
use super::header::Header;
use super::side::{Bands, Granule, Shape};
use super::tables::{BOOKS, CODES, LONG_VALUE_BITS, PACKED_SCALES, QUADS, SCALE_BITS, SCALE_GROUPS, TREBLE};

/// The lines of the spectrum of one channel in one granule.
pub(super) type Spectrum = [f32; 576];

/// The scale factors of a channel, by band. In the right channel of intensity stereo they are the places between left and
/// right, and [`NOWHERE`] means that the band is stored as usual.
pub(super) type Scales = [u8; 39];

const NOWHERE: u8 = 255;

/// Reads the scale factors and values of a channel. `kept` are its scale factors in the granule before, and afterwards those
/// of this one.
pub(super) fn read(
    header: Header,
    granule: &Granule,
    bands: &Bands,
    is_right: bool,
    bits: &mut Bits<'_>,
    kept: &mut Scales,
) -> Spectrum {
    let end = bits.place() + granule.bits;
    let scales = read_scales(header, granule, bands, header.intensity() && is_right, bits, kept);
    let gains = gains(header, granule, bands, &scales);

    let mut spectrum = [0.0; 576];
    let mut pairs = spectrum.as_chunks_mut::<2>().0.iter_mut().zip(gains);
    let mut left = granule.pairs;
    let mut widths = bands.widths();
    for (book, region) in granule.books.into_iter().zip([granule.regions[0], granule.regions[1], usize::MAX]) {
        let size = left.min(widths.by_ref().take(region).sum::<usize>() / 2);
        left -= size;
        read_pairs(usize::from(book), pairs.by_ref().take(size), bits);
    }
    read_quads(granule.quads, pairs, end, bits);
    bits.go_to(end);
    spectrum
}

fn read_scales(
    header: Header,
    granule: &Granule,
    bands: &Bands,
    places: bool,
    bits: &mut Bits<'_>,
    kept: &mut Scales,
) -> Scales {
    let layout = match bands.long {
        0 => 2,
        long if long < bands.count() => 1,
        _ => 0,
    };
    let (sizes, groups) = if header.is_mpeg1() {
        let [low, high] = SCALE_BITS[usize::from(granule.scale_code)];
        ([low, low, high, high], SCALE_GROUPS[layout])
    } else {
        unpack_sizes(granule.scale_code, places, layout)
    };
    let mut scales = [0; 39];
    let mut slots = scales.iter_mut().zip(kept);
    for (group, (count, size)) in groups.into_iter().zip(sizes).enumerate() {
        for (scale, kept) in slots.by_ref().take(count.into()) {
            if granule.shared & (8 >> group) != 0 {
                *scale = *kept;
                continue;
            }
            *scale = bits.take(size.into()) as u8;
            // In MPEG 2 the largest number stands for no place at all.
            let is_nowhere = !header.is_mpeg1() && size > 0 && *scale == (1 << size) - 1;
            *kept = if is_nowhere { NOWHERE } else { *scale };
        }
    }
    scales
}

/// The numbers of bits of the scale factors in MPEG 2, and the groups of bands that share them.
fn unpack_sizes(code: u16, places: bool, layout: usize) -> ([u8; 4], [u8; 4]) {
    let (mut code, books) = if places { (code / 2, &PACKED_SCALES[3..]) } else { (code, &PACKED_SCALES[..3]) };
    for (moduli, groups) in books {
        let values = moduli.iter().product();
        if code < values {
            let mut sizes = [0; 4];
            for (size, modulus) in sizes.iter_mut().zip(moduli).rev() {
                *size = (code % modulus) as u8;
                code /= modulus;
            }
            return (sizes, groups[layout]);
        }
        code -= values;
    }
    unreachable!("the books cover all codes of nine bits")
}

/// By how much the values of each pair of lines are multiplied.
fn gains(header: Header, granule: &Granule, bands: &Bands, scales: &Scales) -> [f32; 288] {
    let mut gains = [0.0; 288];
    let mut start = 0;
    for (band, (width, scale)) in bands.widths().zip(scales).enumerate() {
        let mut cut = i32::from(*scale);
        if granule.treble && bands.long == bands.count() {
            cut += band.checked_sub(11).and_then(|band| TREBLE.get(band)).copied().map_or(0, i32::from);
        }
        // In steps of 1.5 dB from here on.
        cut <<= if granule.coarse { 2 } else { 1 };
        if let Some(short) = band.checked_sub(bands.long) {
            cut += 8 * i32::from(granule.window_cuts[short % 3]);
        }
        if header.sides() {
            cut += 2;
        }
        let end = start + width / 2;
        gains[start..end].fill(((i32::from(granule.gain) - 210 - cut) as f32 / 4.0).exp2());
        start = end;
    }
    gains
}

/// The heights that stored numbers stand for: their power of 4/3.
fn height(size: u32) -> f32 {
    size as f32 * (size as f32).cbrt()
}

/// Those of the numbers that nearly all values have.
static HEIGHTS: LazyLock<[f32; 15]> = LazyLock::new(|| std::array::from_fn(|size| height(size as u32)));

fn read_pairs<'a>(book: usize, pairs: impl Iterator<Item = (&'a mut [f32; 2], f32)>, bits: &mut Bits<'_>) {
    let start = usize::from(BOOKS[book]);
    let long_value_bits = LONG_VALUE_BITS[book].into();
    let heights = &*HEIGHTS;
    for (pair, gain) in pairs {
        let mut width = 5;
        let mut code = CODES[start + bits.peek(width) as usize];
        while code < 0 {
            bits.skip(width);
            width = (code & 7) as u32;
            code = CODES[start + -(code >> 3) as usize + bits.peek(width) as usize];
        }
        bits.skip((code >> 8) as u32);
        for (value, half) in pair.iter_mut().zip([code & 15, code >> 4 & 15]) {
            let height = match half {
                0 => continue,
                15 => height(15 + bits.take(long_value_bits)),
                size => heights[size as usize],
            };
            *value = signed(height * gain, bits);
        }
    }
}

fn read_quads<'a>(
    second_book: bool,
    mut pairs: impl Iterator<Item = (&'a mut [f32; 2], f32)>,
    end: usize,
    bits: &mut Bits<'_>,
) {
    let book = QUADS[usize::from(second_book)];
    loop {
        let mut code = book[bits.peek(4) as usize];
        if code & 8 == 0 {
            let more = u32::from(code & 3);
            code = book[usize::from(code >> 3) + (bits.peek(4 + more) & ((1 << more) - 1)) as usize];
        }
        bits.skip((code & 7).into());
        // The code that crosses the end is only padding.
        if bits.place() > end {
            return;
        }
        for marks in [code >> 6, code >> 4] {
            let Some((pair, gain)) = pairs.next() else { return };
            for (value, mark) in pair.iter_mut().zip([2, 1]) {
                if marks & mark != 0 {
                    *value = signed(gain, bits);
                }
            }
        }
    }
}

fn signed(value: f32, bits: &mut Bits<'_>) -> f32 {
    if bits.flag() { -value } else { value }
}

/// Turns what the two channels of joint stereo hold into left and right.
pub(super) fn separate(
    header: Header,
    granule: &Granule,
    bands: &Bands,
    places: &mut Scales,
    [left, right]: &mut [Spectrum; 2],
) {
    if !header.intensity() {
        if header.sides() {
            separate_sides(left, right);
        }
        return;
    }
    let windows = if granule.shape == Shape::Short { 3 } else { 1 };
    let last = last_filled(bands, windows, right);
    // The topmost band has no scale factor of its own, so it takes the place of the one below it.
    let below_top = bands.count() - 2 * windows;
    for (window, last) in last.iter().enumerate().take(windows) {
        let centre = if header.is_mpeg1() { 3 } else { 0 };
        let is_stored = last.is_some_and(|last| last >= below_top + window);
        places[below_top + windows + window] = if is_stored { centre } else { places[below_top + window] };
    }
    let mut start = 0;
    for (band, width) in bands.widths().enumerate() {
        let (left, right) = (&mut left[start..start + width], &mut right[start..start + width]);
        let is_empty = last[band % windows].is_none_or(|last| band > last);
        match spread(header, granule.scale_code & 1 != 0, places[band]).filter(|_| is_empty) {
            Some([to_left, to_right]) => {
                for (left, right) in left.iter_mut().zip(right) {
                    (*left, *right) = (*left * to_left, *left * to_right);
                }
            }
            None if header.sides() => separate_sides(left, right),
            None => {}
        }
        start += width;
    }
}

fn separate_sides(left: &mut [f32], right: &mut [f32]) {
    for (left, right) in left.iter_mut().zip(right) {
        (*left, *right) = (*left + *right, *left - *right);
    }
}

/// The last band of each window that holds anything. Mixed blocks have one for all windows.
fn last_filled(bands: &Bands, windows: usize, right: &Spectrum) -> [Option<usize>; 3] {
    let mut last = [None; 3];
    let mut start = 0;
    for (band, width) in bands.widths().enumerate() {
        if right[start..start + width].iter().any(|value| *value != 0.0) {
            last[band % windows] = Some(band);
        }
        start += width;
    }
    if bands.long > 0 { [last.into_iter().max().flatten(); 3] } else { last }
}

/// How loud a sound at this place is left and right.
fn spread(header: Header, is_wide: bool, place: u8) -> Option<[f32; 2]> {
    let [left, right] = if header.is_mpeg1() {
        let share = (f32::from(place) * std::f32::consts::PI / 12.0).tan();
        match place {
            0..6 => [share / (1.0 + share), 1.0 / (1.0 + share)],
            6 => [1.0, 0.0],
            _ => return None,
        }
    } else {
        if place >= 64 {
            return None;
        }
        let steps = f32::from(place.div_ceil(2)) * if is_wide { 2.0 } else { 1.0 };
        let softer = (-steps / 4.0).exp2();
        if place % 2 == 1 { [softer, 1.0] } else { [1.0, softer] }
    };
    // The gains were lowered for channels that hold sum and difference, which these don't.
    let restore = if header.sides() { std::f32::consts::SQRT_2 } else { 1.0 };
    Some([left * restore, right * restore])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_books_never_point_outside() {
        for (book, start) in BOOKS.into_iter().enumerate() {
            let start = usize::from(start);
            let mut open = vec![(start, 5)];
            while let Some((from, width)) = open.pop() {
                for code in &CODES[from..from + (1 << width)] {
                    if *code < 0 {
                        assert!(code & 7 != 0, "book {book}");
                        open.push((start + -(code >> 3) as usize, code & 7));
                    } else {
                        assert!(code >> 8 <= width, "book {book}: a code is longer than what was read");
                    }
                }
            }
        }
        for book in QUADS {
            for code in book[..16].iter().filter(|code| **code & 8 == 0) {
                assert!(usize::from(code >> 3) + (1 << (code & 3)) <= book.len());
            }
        }
    }

    #[test]
    fn unpacks_every_code_of_mpeg_2() {
        assert_eq!(unpack_sizes(0, false, 0), ([0, 0, 0, 0], [6, 5, 5, 5]));
        assert_eq!(unpack_sizes(399, false, 0), ([4, 4, 3, 3], [6, 5, 5, 5]));
        assert_eq!(unpack_sizes(511, false, 2), ([3, 2, 0, 0], [18, 18, 0, 0]));
        assert_eq!(unpack_sizes(511, true, 0), ([3, 2, 0, 0], [8, 8, 5, 0]));
        for code in 0..512 {
            for places in [false, true] {
                for (layout, most) in [21, 35, 36].into_iter().enumerate() {
                    let (_, groups) = unpack_sizes(code, places, layout);
                    assert!(groups.iter().sum::<u8>() <= most, "code {code}");
                }
            }
        }
    }
}
