use std::f64::consts::PI;
use std::sync::LazyLock;

use super::side::{Bands, Granule, Shape};
use super::spectrum::Spectrum;
use super::tables::WINDOW;

/// The spectrum is divided into this many equal parts.
const PARTS: usize = 32;
/// Lines in each part, which are also its samples over time.
const LINES: usize = 18;

struct Tables {
    /// How each line of a part sounds over two granules, for each [`Shape`] of long blocks.
    long: [[[f32; 2 * LINES]; LINES]; 4],
    /// The same for a window of a short block.
    short: [[f32; 12]; 6],
    /// Halves of a cosine transform are put together with these: for a transform of size n they begin at n / 2.
    halves: [f32; PARTS],
    window: [f32; 512],
    /// How much of each line stays in its part, and how much of it leaks from the part beside it.
    leaks: [[f32; 2]; 8],
}

static TABLES: LazyLock<Box<Tables>> = LazyLock::new(|| {
    let mut tables = Box::new(Tables {
        long: [[[0.0; 36]; 18]; 4],
        short: [[0.0; 12]; 6],
        halves: [0.0; 32],
        window: [0.0; 512],
        leaks: [[0.0; 2]; 8],
    });
    let cosine = |size: f64, time: usize, line: usize| {
        (PI / (2.0 * size) * (2.0 * time as f64 + 1.0 + size / 2.0) * (2.0 * line as f64 + 1.0)).cos()
    };
    for shape in [Shape::Long, Shape::Start, Shape::Stop] {
        for (line, wave) in tables.long[shape as usize].iter_mut().enumerate() {
            for (time, value) in wave.iter_mut().enumerate() {
                *value = (window(shape, time) * cosine(36.0, time, line)) as f32;
            }
        }
    }
    for (line, wave) in tables.short.iter_mut().enumerate() {
        for (time, value) in wave.iter_mut().enumerate() {
            *value = (window(Shape::Short, time) * cosine(12.0, time, line)) as f32;
        }
    }
    for half in [1, 2, 4, 8, 16] {
        for (index, value) in tables.halves[half..2 * half].iter_mut().enumerate() {
            *value = (0.5 / ((index as f64 + 0.5) * PI / (2 * half) as f64).cos()) as f32;
        }
    }
    for (index, value) in WINDOW.into_iter().enumerate() {
        let value = value as f32 / 65536.0;
        tables.window[index] = value;
        if index > 0 {
            tables.window[512 - index] = if index % 64 == 0 { value } else { -value };
        }
    }
    let leaks = [0.6, 0.535, 0.33, 0.185, 0.095, 0.041, 0.0142, 0.0037_f64];
    tables.leaks = leaks.map(|leak| [1.0, leak].map(|part| (part / (1.0 + leak * leak).sqrt()) as f32));
    tables
});

/// How much of a block is heard at each of its 36 times. A short block has 12.
fn window(shape: Shape, time: usize) -> f64 {
    let slope = |time: usize, size: f64| (PI / size * (time as f64 + 0.5)).sin();
    match (shape, time) {
        (Shape::Start, 18..24) | (Shape::Stop, 12..18) => 1.0,
        (Shape::Start, 24..30) => slope(time - 18, 12.0),
        (Shape::Stop, 6..12) => slope(time - 6, 12.0),
        (Shape::Start, 30..) | (Shape::Stop, ..6) => 0.0,
        (Shape::Short, _) => slope(time, 12.0),
        _ => slope(time, 36.0),
    }
}

/// What a channel keeps from one granule to the next.
#[derive(Clone, Debug)]
pub(super) struct Channel {
    /// The second half of the last blocks, by part.
    tails: [[f32; LINES]; PARTS],
    /// The last sixteen sets of 64 values that the parts were put together to. The newest begins at `newest`.
    history: [f32; 1024],
    newest: usize,
}

impl Channel {
    pub const fn new() -> Self {
        Self { tails: [[0.0; LINES]; PARTS], history: [0.0; 1024], newest: 0 }
    }

    /// Turns the spectrum of a granule into its samples.
    pub fn play(&mut self, mut spectrum: Spectrum, granule: &Granule, bands: &Bands) -> Spectrum {
        // As many parts as the long bands of a mixed block cover.
        let long_parts = if granule.mixed { 2 } else { 0 };
        let mut joints = PARTS - 1;
        if granule.shape == Shape::Short {
            sort_windows(&mut spectrum[LINES * long_parts..], bands);
            joints = long_parts / 2;
        }
        remove_leaks(&mut spectrum, joints);

        let mut samples = [0.0; 576];
        let mut times = [[0.0; PARTS]; LINES];
        for (part, (lines, tail)) in spectrum.as_chunks::<LINES>().0.iter().zip(&mut self.tails).enumerate() {
            let shape = if part < long_parts { Shape::Long } else { granule.shape };
            for (time, value) in blocks(lines, shape, tail).into_iter().enumerate() {
                // Every second part runs backwards through its frequencies.
                times[time][part] = if part % 2 == 1 && time % 2 == 1 { -value } else { value };
            }
        }
        for (parts, out) in times.into_iter().zip(samples.as_chunks_mut::<PARTS>().0) {
            self.join(parts, out);
        }
        samples
    }

    /// Puts one value of each part together to 32 samples.
    fn join(&mut self, parts: [f32; PARTS], out: &mut [f32; PARTS]) {
        let waves = cosines(parts);
        self.newest = (self.newest + 1024 - 64) % 1024;
        let set = &mut self.history[self.newest..][..64];
        // The transform has 32 values; the rest of the 64 repeat them.
        set[..16].copy_from_slice(&waves[16..]);
        set[16] = 0.0;
        for (value, wave) in set[17..49].iter_mut().zip(waves.iter().rev()) {
            *value = -wave;
        }
        for (value, wave) in set[49..].iter_mut().zip(&waves[1..]) {
            *value = -wave;
        }
        for (index, window) in TABLES.window.as_chunks::<64>().0.iter().enumerate() {
            let (first, second) = window.split_at(32);
            for (window, start) in [(first, 128 * index), (second, 128 * index + 96)] {
                let set = &self.history[(self.newest + start) % 1024..][..32];
                for ((out, value), window) in out.iter_mut().zip(set).zip(window) {
                    *out += value * window;
                }
            }
        }
    }
}

/// Short blocks store one window after the other in each band. This puts the lines of the same frequency side by side.
fn sort_windows(lines: &mut [f32], bands: &Bands) {
    let mut start = 0;
    let mut stored = [0.0; 576];
    stored[..lines.len()].copy_from_slice(lines);
    for width in bands.widths().skip(bands.long).step_by(3) {
        for (index, value) in lines[start..start + 3 * width].iter_mut().enumerate() {
            *value = stored[start + index % 3 * width + index / 3];
        }
        start += 3 * width;
    }
}

/// The parts of the encoder's filter overlap a little. This takes out what leaked over each of the first `joints` joints.
fn remove_leaks(spectrum: &mut Spectrum, joints: usize) {
    for joint in 1..=joints {
        let (below, above) = spectrum.split_at_mut(LINES * joint);
        for ((below, above), [stay, leak]) in below.iter_mut().rev().zip(above).zip(TABLES.leaks) {
            (*below, *above) = (*below * stay + *above * leak, *above * stay - *below * leak);
        }
    }
}

/// The samples of one part, from its lines and the tail of the block before.
fn blocks(lines: &[f32; LINES], shape: Shape, tail: &mut [f32; LINES]) -> [f32; LINES] {
    let mut wave = [0.0; 2 * LINES];
    let mut add = |line: f32, start: usize, shape: &[f32]| {
        for (wave, value) in wave[start..].iter_mut().zip(shape) {
            *wave += line * value;
        }
    };
    if shape == Shape::Short {
        for (index, line) in lines.iter().enumerate() {
            add(*line, 6 + 6 * (index % 3), &TABLES.short[index / 3]);
        }
    } else {
        for (line, shape) in lines.iter().zip(&TABLES.long[shape as usize]) {
            // The upper part of most spectra is empty.
            if *line != 0.0 {
                add(*line, 0, shape);
            }
        }
    }
    let samples = std::array::from_fn(|time| wave[time] + tail[time]);
    tail.copy_from_slice(&wave[LINES..]);
    samples
}

/// The cosine transform of type II: value k is the sum of `x[n] * cos((n + 1/2) * k * PI / 32)`.
fn cosines(mut x: [f32; PARTS]) -> [f32; PARTS] {
    split_transform(&mut x, &mut [0.0; PARTS]);
    x
}

/// Halves the transform until nothing is left of it, after Byeong Gi Lee.
fn split_transform(x: &mut [f32], spare: &mut [f32]) {
    let half = x.len() / 2;
    if half == 0 {
        return;
    }
    for (index, factor) in TABLES.halves[half..2 * half].iter().enumerate() {
        let (first, last) = (x[index], x[2 * half - 1 - index]);
        spare[index] = first + last;
        spare[half + index] = (first - last) * factor;
    }
    let (even, odd) = spare.split_at_mut(half);
    let (spare_even, spare_odd) = x.split_at_mut(half);
    split_transform(even, spare_even);
    split_transform(odd, spare_odd);
    for index in 0..half {
        x[2 * index] = even[index];
        x[2 * index + 1] = odd[index] + odd.get(index + 1).copied().unwrap_or(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_transform_is_the_slow_one() {
        let x: [f32; 32] = std::array::from_fn(|n| ((n * n * 7 + 3) % 17) as f32 - 8.0);
        for (k, value) in cosines(x).into_iter().enumerate() {
            let slow: f64 = x
                .iter()
                .enumerate()
                .map(|(n, x)| f64::from(*x) * ((n as f64 + 0.5) * k as f64 * PI / 32.0).cos())
                .sum();
            assert!((f64::from(value) - slow).abs() < 1e-4, "{k}: {value} instead of {slow}");
        }
    }

    #[test]
    fn what_one_window_takes_the_next_gives_back() {
        for time in 0..18 {
            for (before, after) in [(Shape::Long, Shape::Long), (Shape::Long, Shape::Start), (Shape::Stop, Shape::Long)]
            {
                let sum = window(before, time + 18).powi(2) + window(after, time).powi(2);
                assert!((sum - 1.0).abs() < 1e-12, "{before:?} to {after:?} at {time}");
            }
        }
        for time in 0..6 {
            let [short, start, stop] = [(Shape::Short, 6), (Shape::Start, 24), (Shape::Stop, 6)]
                .map(|(shape, from)| window(shape, from + time).powi(2));
            let next = window(Shape::Short, time).powi(2);
            for sum in [short + next, start + next, short + stop] {
                assert!((sum - 1.0).abs() < 1e-12, "short blocks at {time}");
            }
        }
    }
}
