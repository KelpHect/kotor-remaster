use std::f64::consts::PI;
use std::sync::LazyLock;

use super::side::{Bands, Granule, Shape};
use super::spectrum::Spectrum;
use super::tables::WINDOW;

/// The spectrum is divided into this many equal parts.
const PARTS: usize = 32;
/// Lines in each part, which are also its samples over time.
const LINES: usize = 18;

/// The values of a part over a granule.
type Times = [f32; LINES];

struct Tables {
    /// How each line of a long block sounds at its times 0 to 8 and 18 to 26. The others are mirror images of these.
    long: [Times; LINES],
    /// How much of a block is heard at each time, for each [`Shape`] of long blocks.
    windows: [[f32; 2 * LINES]; 4],
    /// How each line of a short block sounds, with its window.
    short: [[f32; 12]; 6],
    /// Halves of a cosine transform are put together with these: for a transform of size n they begin at n / 2.
    halves: [f32; PARTS],
    /// For each half of the last sets.
    window: [[f32; PARTS]; 16],
    /// How much of each line stays in its part, and how much of it leaks from the part beside it.
    leaks: [[f32; 2]; 8],
}

static TABLES: LazyLock<Box<Tables>> = LazyLock::new(|| {
    let mut tables = Box::new(Tables {
        long: [[0.0; 18]; 18],
        windows: [[0.0; 36]; 4],
        short: [[0.0; 12]; 6],
        halves: [0.0; 32],
        window: [[0.0; 32]; 16],
        leaks: [[0.0; 2]; 8],
    });
    let cosine = |size: f64, time: usize, line: usize| {
        (PI / (2.0 * size) * (2.0 * time as f64 + 1.0 + size / 2.0) * (2.0 * line as f64 + 1.0)).cos()
    };
    for (line, wave) in tables.long.iter_mut().enumerate() {
        for (time, value) in (0..9).chain(18..27).zip(wave) {
            *value = cosine(36.0, time, line) as f32;
        }
    }
    for shape in [Shape::Long, Shape::Start, Shape::Stop] {
        for (time, value) in tables.windows[shape as usize].iter_mut().enumerate() {
            *value = window(shape, time) as f32;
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
    let window = tables.window.as_flattened_mut();
    for (index, value) in WINDOW.into_iter().enumerate() {
        let value = value as f32 / 65536.0;
        window[index] = value;
        if index > 0 {
            window[512 - index] = if index % 64 == 0 { value } else { -value };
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
    tails: [Times; PARTS],
    /// The last sets of 64 values that the parts were put together to, in halves, and which of them is the newest.
    history: [[[f32; PARTS]; 2]; 16],
    newest: usize,
}

impl Channel {
    pub const fn new() -> Self {
        Self { tails: [[0.0; LINES]; PARTS], history: [[[0.0; PARTS]; 2]; 16], newest: 0 }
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

        let mut parts = [[0.0; LINES]; PARTS];
        let all = spectrum.as_chunks::<LINES>().0.iter().zip(&mut self.tails).zip(&mut parts).enumerate();
        for (part, ((lines, tail), out)) in all {
            *out = blocks(lines, if part < long_parts { Shape::Long } else { granule.shape }, tail);
            if part % 2 == 1 {
                // Every second part runs backwards through its frequencies.
                for value in out.iter_mut().skip(1).step_by(2) {
                    *value = -*value;
                }
            }
        }
        split_transform(&mut parts, &mut [[0.0; LINES]; PARTS]);
        let mut samples = [0.0; 576];
        for (time, out) in samples.as_chunks_mut::<PARTS>().0.iter_mut().enumerate() {
            self.join(parts.each_ref().map(|wave| wave[time]), out);
        }
        samples
    }

    /// Puts the transform of one value of each part together to 32 samples.
    fn join(&mut self, waves: [f32; PARTS], out: &mut [f32; PARTS]) {
        self.newest = (self.newest + 15) % 16;
        let set = self.history[self.newest].as_flattened_mut();
        // The transform has 32 values; the rest of the 64 repeat them.
        set[..16].copy_from_slice(&waves[16..]);
        set[16] = 0.0;
        for (value, wave) in set[17..49].iter_mut().zip(waves.iter().rev()) {
            *value = -wave;
        }
        for (value, wave) in set[49..].iter_mut().zip(&waves[1..]) {
            *value = -wave;
        }
        // Of the newest set the first half is used, of the one before the second, and so on.
        let halves: [_; 16] = std::array::from_fn(|age| &self.history[(self.newest + age) % 16][age % 2]);
        for (index, out) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let mut sum = [0.0; 8];
            for (values, window) in halves.iter().zip(&TABLES.window) {
                let (values, window) = (values.as_chunks::<8>().0[index], window.as_chunks::<8>().0[index]);
                for ((sum, value), window) in sum.iter_mut().zip(values).zip(window) {
                    *sum += value * window;
                }
            }
            *out = sum;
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
fn blocks(lines: &Times, shape: Shape, tail: &mut Times) -> Times {
    let mut wave = [0.0; 2 * LINES];
    if shape == Shape::Short {
        for (index, line) in lines.iter().enumerate() {
            let start = 6 + 6 * (index % 3);
            add(&mut wave[start..start + 12], *line, &TABLES.short[index / 3]);
        }
    } else {
        let mut half = [0.0; LINES];
        for (line, shape) in lines.iter().zip(&TABLES.long) {
            // The upper part of most spectra is empty.
            if *line != 0.0 {
                add(&mut half, *line, shape);
            }
        }
        let (first, second) = half.split_at(9);
        for time in 0..9 {
            (wave[time], wave[17 - time]) = (first[time], -first[time]);
            (wave[18 + time], wave[35 - time]) = (second[time], second[time]);
        }
        for (value, window) in wave.iter_mut().zip(&TABLES.windows[shape as usize]) {
            *value *= window;
        }
    }
    let samples = std::array::from_fn(|time| wave[time] + tail[time]);
    tail.copy_from_slice(&wave[LINES..]);
    samples
}

/// Adds a wave of this height to a sound.
fn add(sound: &mut [f32], height: f32, wave: &[f32]) {
    for (sound, value) in sound.iter_mut().zip(wave) {
        *sound += height * value;
    }
}

/// The cosine transform of type II over the parts, for all times at once: value k becomes the sum of
/// `x[n] * cos((n + 1/2) * k * PI / 32)`. It halves the transform until nothing is left of it, after Byeong Gi Lee.
fn split_transform(x: &mut [Times], spare: &mut [Times]) {
    let half = x.len() / 2;
    if half == 0 {
        return;
    }
    for (index, factor) in TABLES.halves[half..2 * half].iter().enumerate() {
        let (first, last) = (x[index], x[2 * half - 1 - index]);
        spare[index] = std::array::from_fn(|time| first[time] + last[time]);
        spare[half + index] = std::array::from_fn(|time| (first[time] - last[time]) * factor);
    }
    let (even, odd) = spare.split_at_mut(half);
    let (spare_even, spare_odd) = x.split_at_mut(half);
    split_transform(even, spare_even);
    split_transform(odd, spare_odd);
    for index in 0..half {
        x[2 * index] = even[index];
        let next = odd.get(index + 1).copied().unwrap_or_default();
        x[2 * index + 1] = std::array::from_fn(|time| odd[index][time] + next[time]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_transform_is_the_slow_one() {
        let x: [Times; 32] =
            std::array::from_fn(|n| std::array::from_fn(|time| ((n * n * 7 + 3 * time) % 17) as f32 - 8.0));
        let mut fast = x;
        split_transform(&mut fast, &mut [[0.0; LINES]; 32]);
        for (k, values) in fast.iter().enumerate() {
            for (time, value) in values.iter().enumerate() {
                let slow = x
                    .iter()
                    .enumerate()
                    .map(|(n, x)| f64::from(x[time]) * ((n as f64 + 0.5) * k as f64 * PI / 32.0).cos());
                let slow: f64 = slow.sum();
                assert!((f64::from(*value) - slow).abs() < 1e-4, "{k} at {time}: {value} instead of {slow}");
            }
        }
    }

    #[test]
    fn long_blocks_are_their_transform_with_a_window() {
        for shape in [Shape::Long, Shape::Start, Shape::Stop] {
            for line in 0..LINES {
                let mut lines = [0.0; LINES];
                lines[line] = 2.0;
                let mut tail = [1.0; LINES];
                let samples = blocks(&lines, shape, &mut tail).map(|sample| sample - 1.0);
                for (time, sample) in samples.into_iter().chain(tail).enumerate() {
                    let angle = PI / 72.0 * (2.0 * time as f64 + 19.0) * (2.0 * line as f64 + 1.0);
                    let expected = 2.0 * angle.cos() * window(shape, time);
                    assert!((f64::from(sample) - expected).abs() < 1e-6, "{shape:?}: line {line} at {time}");
                }
            }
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
