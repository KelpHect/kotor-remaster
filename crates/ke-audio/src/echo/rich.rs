use super::{Delay, Room, frames, settle};
use crate::mixer::RATE;

/// The published values of EAX 3 for each room of `soundeax.2da`, which K1 has too (0x0074c610). Levels are in hundredths of a
/// decibel.
struct Preset {
    /// In metres.
    size: f32,
    diffusion: f32,
    /// How much softer the echo is at 5 kHz.
    dullness: f32,
    /// In how many seconds it falls to a thousandth, and what part of that time it takes at 5 kHz.
    decay: f32,
    decay_high: f32,
    /// How loud the first reflections are, and when they begin.
    early: f32,
    early_start: f32,
    /// The same for the rest, counted from the first reflections.
    late: f32,
    late_start: f32,
    /// A single echo that comes back.
    repeat: f32,
    repeat_depth: f32,
}

/// How loud the echo of every room is, in hundredths of a decibel.
const LOUDNESS: f32 = -1000.0;

#[rustfmt::skip]
const PRESETS: [[f32; 11]; 23] = [
    [7.5, 1.0, -100.0, 1.49, 0.83, -2602.0, 0.007, 200.0, 0.011, 0.25, 0.0],
    [1.4, 1.0, -6000.0, 0.17, 0.1, -1204.0, 0.001, 207.0, 0.002, 0.25, 0.0],
    [1.9, 1.0, -454.0, 0.4, 0.83, -1646.0, 0.002, 53.0, 0.003, 0.25, 0.0],
    [1.4, 1.0, -1200.0, 1.49, 0.54, -370.0, 0.007, 1030.0, 0.011, 0.25, 0.0],
    [2.5, 1.0, -6000.0, 0.5, 0.1, -1376.0, 0.003, -1104.0, 0.004, 0.25, 0.0],
    [11.6, 1.0, -300.0, 2.31, 0.64, -711.0, 0.012, 83.0, 0.017, 0.25, 0.0],
    [21.6, 1.0, -476.0, 4.32, 0.59, -789.0, 0.02, -289.0, 0.03, 0.25, 0.0],
    [19.6, 1.0, -500.0, 3.92, 0.7, -1230.0, 0.02, -2.0, 0.029, 0.25, 0.0],
    [14.6, 1.0, 0.0, 2.91, 1.3, -602.0, 0.015, -302.0, 0.022, 0.25, 0.0],
    [36.2, 1.0, -698.0, 7.24, 0.33, -1166.0, 0.02, 16.0, 0.03, 0.25, 0.0],
    [50.3, 1.0, -1000.0, 10.05, 0.23, -602.0, 0.02, 198.0, 0.03, 0.25, 0.0],
    [1.9, 1.0, -4000.0, 0.3, 0.1, -1831.0, 0.002, -1630.0, 0.03, 0.25, 0.0],
    [1.8, 1.0, -300.0, 1.49, 0.59, -1219.0, 0.007, 441.0, 0.011, 0.25, 0.0],
    [13.5, 1.0, -237.0, 2.7, 0.79, -1214.0, 0.013, 395.0, 0.02, 0.25, 0.0],
    [7.5, 0.3, -270.0, 1.49, 0.86, -1204.0, 0.007, -4.0, 0.011, 0.125, 0.95],
    [38.0, 0.3, -3300.0, 1.49, 0.54, -2560.0, 0.162, -229.0, 0.088, 0.125, 1.0],
    [7.5, 0.5, -800.0, 1.49, 0.67, -2273.0, 0.007, -1691.0, 0.011, 0.25, 0.0],
    [100.0, 0.27, -2500.0, 1.49, 0.21, -2780.0, 0.3, -1434.0, 0.1, 0.25, 1.0],
    [17.5, 1.0, -1000.0, 1.49, 0.83, -10000.0, 0.061, 500.0, 0.025, 0.125, 0.7],
    [42.5, 0.21, -2000.0, 1.49, 0.5, -2466.0, 0.179, -1926.0, 0.1, 0.25, 1.0],
    [8.3, 1.0, 0.0, 1.65, 1.5, -1363.0, 0.008, -1153.0, 0.012, 0.25, 0.0],
    [1.7, 0.8, -1000.0, 2.81, 0.14, 429.0, 0.014, 1023.0, 0.021, 0.25, 0.0],
    [1.8, 1.0, -4000.0, 1.49, 0.1, -449.0, 0.007, 1700.0, 0.011, 0.25, 0.0],
];

impl Preset {
    fn of(room: u8) -> Self {
        let [size, diffusion, dullness, decay, decay_high, early, early_start, late, late_start, repeat, repeat_depth] =
            PRESETS[usize::from(room)];
        Self {
            size,
            diffusion,
            dullness,
            decay,
            decay_high,
            early,
            early_start,
            late,
            late_start,
            repeat,
            repeat_depth,
        }
    }
}

const LINES: usize = 8;

/// How the lengths of the lines differ, and with which sign each one is heard left and right.
const SPREAD: [f32; LINES] = [1.0, 1.17, 1.35, 1.55, 1.74, 1.93, 2.12, 2.33];
const SIGNS: [[f32; LINES]; 2] =
    [[1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0], [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0]];

/// When the first reflections come in each ear, in parts of the time until the rest begins, and with which sign.
const REFLECTIONS: [[(f32, f32); 6]; 2] = [
    [(0.0, 1.0), (0.14, -1.0), (0.31, 1.0), (0.5, -1.0), (0.72, 1.0), (0.93, -1.0)],
    [(0.0, -1.0), (0.09, 1.0), (0.24, 1.0), (0.43, -1.0), (0.66, -1.0), (0.88, 1.0)],
];

/// An echo made from the published values, as the algorithm of the sound cards isn't known.
///
/// Delay lines feed back into each other (Jot and Chaigne, "Digital delay networks for designing artificial
/// reverberators", 1991). Before them come single reflections. The original's Creative driver also changed the pitch a
/// little and took more from far sounds, which is missing here.
#[derive(Debug)]
pub(super) struct Rich {
    sound: Delay,
    /// For each ear when a reflection comes, and how loud it is.
    reflections: [[(usize, f32); 6]; 2],
    blur: [Line; 2],
    blurs: f32,
    before: Delay,
    start: usize,
    lines: [Line; LINES],
    late: f32,
    repeats: [Delay; 2],
    repeat: usize,
    repeat_keeps: f32,
    dull: [Dull; 2],
    length: u32,
}

impl Rich {
    pub fn new() -> Self {
        let mut this = Self {
            sound: Delay::new(),
            reflections: [[(0, 0.0); 6]; 2],
            blur: std::array::from_fn(|_| Line::new()),
            blurs: 0.0,
            before: Delay::new(),
            start: 0,
            lines: std::array::from_fn(|_| Line::new()),
            late: 0.0,
            repeats: [Delay::new(), Delay::new()],
            repeat: 1,
            repeat_keeps: 0.0,
            dull: [Dull::default(); 2],
            length: 0,
        };
        this.enter(0);
        this
    }

    /// Goes to a room and forgets the sounds of the one before.
    pub fn enter(&mut self, room: u8) {
        let preset = Preset::of(room);
        // The lines are about as long as a sound flies between two walls.
        let base = (0.67 * preset.size / 343.0).clamp(0.004, 0.045);
        let mut total = 0;
        for (line, spread) in self.lines.iter_mut().zip(SPREAD) {
            line.set_length(next_prime(frames(base * spread)));
            total += line.length;
            let seconds = line.length as f32 / RATE as f32;
            line.keeps = 10.0_f32.powf(-3.0 * seconds / preset.decay);
            let high = 10.0_f32.powf(-3.0 * seconds / (preset.decay * preset.decay_high));
            line.dull = Dull::new(high / line.keeps);
        }
        let shortest = self.lines[0].length as f32 / RATE as f32;
        // Until the whole energy of the lines is 1, so that the levels of the preset are right.
        let norm = (total as f32 * 1e6_f32.ln() / (preset.decay * RATE as f32)).sqrt().min(4.0);
        self.late = gain(LOUDNESS + preset.late) * norm;
        self.start = frames((preset.early_start + preset.late_start - shortest).max(0.0));
        for (blur, length) in self.blur.iter_mut().zip([53, 79]) {
            blur.set_length(length);
        }
        self.blurs = 0.6 * preset.diffusion;

        let window = preset.late_start.clamp(0.002, 0.06);
        let heights: [f32; 6] = std::array::from_fn(|index| 0.82_f32.powi(index as i32));
        let energy = heights.iter().map(|height| height * height).sum::<f32>().sqrt();
        let early = gain(LOUDNESS + preset.early) / energy;
        self.reflections = REFLECTIONS.map(|ear| {
            let mut heights = heights.into_iter();
            ear.map(|(place, sign)| {
                let height = heights.next().unwrap_or_default();
                (frames(preset.early_start + window * place).max(1), sign * height * early)
            })
        });
        self.dull = [Dull::new(gain(preset.dullness)); 2];
        self.repeat = frames(preset.repeat);
        self.repeat_keeps = 0.6 * preset.repeat_depth;
        for delay in [&mut self.sound, &mut self.before].into_iter().chain(&mut self.repeats) {
            delay.clear();
        }
        let repeats =
            if self.repeat_keeps > 0.0 { 1e-5_f32.ln() / self.repeat_keeps.ln() * preset.repeat } else { 0.0 };
        self.length = frames(0.5 + repeats + preset.decay * 5.0 / 3.0) as u32;
    }
}

impl Room for Rich {
    fn next(&mut self, input: f32) -> [f32; 2] {
        self.sound.push(input);
        let reflections = self.reflections.map(|ear| ear.map(|(time, height)| self.sound.get(time) * height));
        let mut heard = reflections.map(|ear| ear.into_iter().sum::<f32>());

        let mut sound = input;
        for blur in &mut self.blur {
            let old = blur.old();
            let new = sound + self.blurs * old;
            blur.push(new);
            sound = old - self.blurs * new;
        }
        self.before.push(sound);
        let norm = (LINES as f32).sqrt().recip();
        let sound = self.before.get(self.start) * norm;

        let old: [f32; LINES] = std::array::from_fn(|line| self.lines[line].old());
        let mut back = [0.0; LINES];
        for ((back, line), old) in back.iter_mut().zip(&mut self.lines).zip(old) {
            *back = line.dull.next(old * line.keeps);
        }
        let shared = back.iter().sum::<f32>() * 2.0 / LINES as f32;
        for (index, (line, back)) in self.lines.iter_mut().zip(back).enumerate() {
            line.push(back - shared + if index % 2 == 0 { sound } else { -sound });
        }
        for (ear, heard) in heard.iter_mut().enumerate() {
            let sum: f32 = old.iter().zip(SIGNS[ear]).map(|(old, sign)| old * sign).sum();
            let mut late = sum * norm * self.late;
            if self.repeat_keeps > 0.0 {
                late += self.repeat_keeps * self.repeats[ear].get(self.repeat - 1);
                self.repeats[ear].push(settle(late));
            }
            *heard = self.dull[ear].next(*heard + late);
        }
        heard
    }

    fn length(&self) -> u32 {
        self.length
    }
}

/// A delay whose end feeds something.
#[derive(Debug)]
struct Line {
    samples: Box<[f32]>,
    length: usize,
    place: usize,
    /// What is left of a sample at its end, and how much of the high tones.
    keeps: f32,
    dull: Dull,
}

impl Line {
    /// Longer than the longest line of the largest room.
    const SIZE: usize = 6000;

    fn new() -> Self {
        Self { samples: vec![0.0; Self::SIZE].into(), length: 1, place: 0, keeps: 0.0, dull: Dull::default() }
    }

    fn set_length(&mut self, length: usize) {
        (self.length, self.place) = (length, 0);
        self.samples[..length].fill(0.0);
    }

    fn old(&self) -> f32 {
        self.samples[self.place]
    }

    fn push(&mut self, sample: f32) {
        self.samples[self.place] = settle(sample);
        self.place = if self.place + 1 == self.length { 0 } else { self.place + 1 };
    }
}

/// A filter that makes high tones softer.
#[derive(Clone, Copy, Debug, Default)]
struct Dull {
    keeps: f32,
    last: f32,
}

impl Dull {
    /// A filter after which this much is left at 5 kHz.
    fn new(gain: f32) -> Self {
        if gain >= 0.9999 {
            return Self::default();
        }
        let power = gain * gain;
        let a = 1.0 - power * (std::f32::consts::TAU * 5000.0 / RATE as f32).cos();
        let root = (a * a - (1.0 - power) * (1.0 - power)).max(0.0).sqrt();
        Self { keeps: ((a - root) / (1.0 - power)).clamp(0.0, 0.99999), last: 0.0 }
    }

    fn next(&mut self, input: f32) -> f32 {
        self.last = settle((1.0 - self.keeps) * input + self.keeps * self.last);
        self.last
    }
}

/// The factor for a level in hundredths of a decibel.
fn gain(level: f32) -> f32 {
    10.0_f32.powf(level / 2000.0)
}

/// Lengths that have no common factor give the densest echo.
fn next_prime(from: usize) -> usize {
    let is_prime = |number: &usize| (2..).take_while(|n| n * n <= *number).all(|n| !number.is_multiple_of(n));
    (from.max(2)..).find(is_prime).unwrap_or(from)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{answer, decay};
    use super::*;

    #[test]
    fn reflections_come_first_and_the_rest_after_them() {
        for room in 1..=22 {
            let preset = Preset::of(room);
            let mut rich = Rich::new();
            rich.enter(room);
            let heard = answer(&mut rich, 0.6);
            let first = heard.iter().position(|[left, _]| *left != 0.0).expect("an echo");
            assert_eq!(first, frames(preset.early_start).max(1), "room {room}");
        }
    }

    #[test]
    fn falls_to_a_thousandth_in_the_time_of_the_room() {
        for room in [3, 5, 8, 12, 20] {
            let mut rich = Rich::new();
            rich.enter(room);
            let (measured, expected) = (decay(&answer(&mut rich, 2.5), 0.2, 1.2), Preset::of(room).decay);
            // Rooms that swallow high tones fall faster at first.
            assert!((0.7..1.15).contains(&(measured / expected)), "room {room}: {measured} s instead of {expected}");
        }
    }

    #[test]
    fn the_filter_has_its_gain_at_five_kilohertz() {
        for gain in [0.1, 0.5, 0.9] {
            let mut filter = Dull::new(gain);
            let sound = (0..9600).map(|time| (std::f32::consts::TAU * 5000.0 * time as f32 / RATE as f32).sin());
            let most = sound.map(|sample| filter.next(sample)).skip(4800).fold(0.0_f32, |most, s| most.max(s.abs()));
            assert!((most - gain).abs() < 0.01, "{most} instead of {gain}");
        }
    }

    #[test]
    fn a_line_holds_the_largest_room() {
        for room in 0..=22 {
            Rich::new().enter(room);
        }
        assert_eq!([next_prime(1), next_prime(8), next_prime(53)], [2, 11, 53]);
    }
}
