use super::{Delay, Room, frames, settle};
use crate::mixer::RATE;

/// What Miles knows about each room of `soundeax.2da`: how loud its echo is, in how many seconds it falls to a thousandth,
/// how dull it is, and after how many seconds it begins (`Mss32.dll` 0x2112b080).
const ROOMS: [[f32; 4]; 23] = [
    [0.0, 1.493, 0.5, 0.011],
    [0.25, 0.1, 0.1, 0.002],
    [0.417, 0.4, 0.666, 0.003],
    [0.75, 1.499, 0.166, 0.011],
    [0.208, 0.478, 0.1, 0.004],
    [0.3, 2.309, 0.68, 0.017],
    [0.403, 4.279, 0.5, 0.03],
    [0.5, 3.961, 0.5, 0.029],
    [0.5, 2.886, 1.304, 0.022],
    [0.361, 7.284, 0.332, 0.03],
    [0.5, 10.0, 0.3, 0.03],
    [0.153, 0.259, 0.55, 0.03],
    [0.361, 1.493, 0.5, 0.011],
    [0.444, 2.697, 0.638, 0.02],
    [0.25, 1.752, 0.776, 0.011],
    [0.111, 3.145, 0.472, 0.088],
    [0.111, 2.767, 0.224, 0.011],
    [0.2, 0.8, 0.2, 0.3],
    [0.55, 3.0, 0.55, 0.043],
    [0.12, 0.8, 0.18, 0.1],
    [0.208, 1.652, 1.5, 0.012],
    [0.652, 2.886, 0.25, 0.021],
    [1.0, 1.499, 0.1, 0.011],
];

/// The four circles in which the sound runs, in seconds.
const CIRCLES: [f32; 4] = [0.0297, 0.0371, 0.0411, 0.0437];

/// The echo that Miles makes itself: four circles side by side, and two filters that blur them (`Mss32.dll` 0x2112ad70).
#[derive(Debug)]
pub(super) struct Plain {
    room: [f32; 4],
    before: Delay,
    dull: LowPass,
    circles: [Circle; 4],
    blur: [Circle; 2],
}

impl Plain {
    pub fn new() -> Self {
        let mut this = Self {
            room: ROOMS[0],
            before: Delay::new(),
            dull: LowPass::default(),
            circles: CIRCLES.map(Circle::new),
            blur: [0.005, 0.0017].map(Circle::new),
        };
        for blur in &mut this.blur {
            blur.keeps = 0.7;
        }
        this
    }

    /// Changes the room. What runs in circles goes on in the new one.
    pub fn enter(&mut self, room: u8) {
        self.room = ROOMS[usize::from(room)];
        let [_, decay, dullness, _] = self.room;
        self.dull.set(dullness);
        for (circle, length) in self.circles.iter_mut().zip(CIRCLES) {
            circle.keeps = 0.001_f32.powf(length / decay);
        }
    }
}

impl Room for Plain {
    fn next(&mut self, input: f32) -> [f32; 2] {
        let [loudness, _, _, start] = self.room;
        self.before.push(input * loudness);
        let sound = self.dull.next(self.before.get(frames(start)));
        let mut sum = 0.0;
        for circle in &mut self.circles {
            let old = circle.old();
            circle.push(old * circle.keeps + sound);
            sum += old;
        }
        let [first, second] = &mut self.blur;
        let old = first.old();
        let new = first.keeps * old + sum;
        first.push(new);
        let blurred = old - first.keeps * new;

        let old = second.old();
        let new = 0.25 * blurred + second.keeps * old;
        second.push(new);
        // The right ear hears it a little different.
        let other = 0.15 * blurred + second.keeps * old;
        [old - second.keeps * new, old - second.keeps * other]
    }

    fn length(&self) -> u32 {
        let [_, decay, _, start] = self.room;
        // Until a hundred thousandth is left.
        frames(start + 0.1 + decay * 5.0 / 3.0) as u32
    }
}

/// The last samples of a sound in a circle of a fixed length.
#[derive(Debug)]
struct Circle {
    samples: Box<[f32]>,
    place: usize,
    /// What is left of a sample after one round.
    keeps: f32,
}

impl Circle {
    fn new(seconds: f32) -> Self {
        Self { samples: vec![0.0; frames(seconds)].into(), place: 0, keeps: 0.0 }
    }

    fn old(&self) -> f32 {
        self.samples[self.place]
    }

    fn push(&mut self, sample: f32) {
        self.samples[self.place] = settle(sample);
        self.place = (self.place + 1) % self.samples.len();
    }
}

/// A Butterworth filter of the second order that keeps the low part of a sound.
#[derive(Debug, Default)]
struct LowPass {
    /// By how much the last inputs and outputs are multiplied.
    scale: f32,
    outputs: [f32; 2],
    last: [f32; 2],
    before_last: [f32; 2],
}

impl LowPass {
    fn set(&mut self, dullness: f32) {
        // Miles mixes at 44.1 kHz, and its number is an angle at that rate.
        let c = 1.0 / (dullness * std::f32::consts::FRAC_PI_8 * 44_100.0 / RATE as f32).tan();
        let root = std::f32::consts::SQRT_2;
        self.scale = 1.0 / ((root + c) * c + 1.0);
        self.outputs = [2.0 * (1.0 - c * c) * self.scale, (1.0 - root * c + c * c) * self.scale];
    }

    fn next(&mut self, input: f32) -> f32 {
        let [[x1, y1], [x2, y2]] = [self.last, self.before_last];
        let output = self.scale * (input + 2.0 * x1 + x2) - self.outputs[0] * y1 - self.outputs[1] * y2;
        self.before_last = self.last;
        self.last = [input, settle(output)];
        output
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{answer, decay};
    use super::*;

    #[test]
    fn begins_after_the_delay_of_the_room_and_its_shortest_circle() {
        for room in 1..=22 {
            let mut plain = Plain::new();
            plain.enter(room);
            let heard = answer(&mut plain, 0.5);
            let first = heard.iter().position(|[left, _]| left.abs() > 1e-9).expect("an echo");
            let start = frames(ROOMS[usize::from(room)][3]) + frames(0.0297);
            // The filters have delays of their own, whose first samples let the sound through turned around.
            assert!((start..start + 4).contains(&first), "room {room}: {first} instead of {start}");
        }
    }

    #[test]
    fn falls_to_a_thousandth_in_the_time_of_the_room() {
        for (room, seconds) in [(3, 1.499), (5, 2.309), (8, 2.886), (6, 4.279)] {
            let mut plain = Plain::new();
            plain.enter(room);
            let measured = decay(&answer(&mut plain, 3.0), 0.3, 1.5);
            assert!((measured / seconds - 1.0).abs() < 0.1, "room {room}: {measured} s");
        }
    }

    #[test]
    fn the_filter_takes_high_tones_and_leaves_low_ones() {
        let strength = |hertz: f32| {
            let mut filter = LowPass::default();
            filter.set(0.5);
            let sound = (0..9600).map(|time| (std::f32::consts::TAU * hertz * time as f32 / RATE as f32).sin());
            sound.map(|sample| filter.next(sample)).skip(4800).fold(0.0_f32, |most, sample| most.max(sample.abs()))
        };
        // Half of the power is left at the edge: 0.5 of an eighth of the circle at 44.1 kHz.
        assert!((strength(2756.25) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
        // An octave higher a quarter is left of a tone, and more so towards the end of the range.
        let c = 1.0 / (0.5 * std::f32::consts::FRAC_PI_8 * 44.1 / 48.0).tan();
        assert!((strength(12_000.0) - 1.0 / (1.0 + c.powi(4)).sqrt()).abs() < 1e-3);
        assert!(strength(200.0) > 0.99);
    }
}
