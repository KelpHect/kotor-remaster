//! What the head and the ears do to a sound from some direction, for people who listen with headphones.
//!
//! This is a model made of formulas (Brown and Duda, "A structural model for binaural sound synthesis", 1998), which needs no
//! table of measurements. A sound reaches the far ear later, and without its high tones, because the head is in the way. The
//! folds of the ears add echoes that depend on the height, and on whether the sound comes from ahead or from behind.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::mixer::RATE;

/// How many frames sound takes for the radius of a head, 87.5 mm at 343 m/s.
const RADIUS: f32 = 0.0875 / 343.0 * RATE as f32;

/// The echoes of the ears: how strong each one is, and what its delay is made of, for samples at 44.1 kHz.
const ECHOES: [(f32, [f32; 3]); 5] = [
    (0.5, [1.0, 2.0, 1.0]),
    (-1.0, [5.0, 4.0, 0.5]),
    (0.5, [5.0, 7.0, 0.5]),
    (-0.25, [5.0, 11.0, 0.5]),
    (0.25, [5.0, 13.0, 0.5]),
];

/// How a sound from one direction reaches one ear. All delays are in frames.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ear {
    delay: f32,
    /// How strong the high tones are, where the low ones have 1.
    high: f32,
    echoes: [f32; 5],
}

impl Ear {
    /// `toward` is the direction to the right, up and ahead, and `side` is -1 for the left ear and 1 for the right one.
    fn new(toward: [f32; 3], side: f32) -> Self {
        let [right, up, ahead] = toward;
        let angle = (right * side).clamp(-1.0, 1.0).acos();
        // The way to the near ear is straight, and that to the far ear leads around the head.
        let way = if angle < FRAC_PI_2 { 1.0 - angle.cos() } else { 1.0 + angle - FRAC_PI_2 };
        // The far ear hears least at 150 degrees. Straight on the other side the ways around the head meet again.
        let high = 1.05 + 0.95 * (angle / 150_f32.to_radians() * PI).cos();
        let sideways = (right.clamp(-1.0, 1.0).asin() / 2.0).cos();
        // 0 is ahead, a quarter of a circle is above, half of it is behind.
        let height = up.atan2(ahead);
        let echoes = ECHOES.map(|(_, [reach, least, share])| {
            let frames = reach * sideways * (share * (FRAC_PI_2 - height)).sin() + least;
            frames.max(0.0) * RATE as f32 / 44_100.0
        });
        Self { delay: way * RADIUS, high, echoes }
    }

    fn blend(from: &Self, to: &Self, share: f32) -> Self {
        let blend = |from: f32, to: f32| from + (to - from) * share;
        Self {
            delay: blend(from.delay, to.delay),
            high: blend(from.high, to.high),
            echoes: std::array::from_fn(|echo| blend(from.echoes[echo], to.echoes[echo])),
        }
    }
}

/// The last samples of a sound.
#[derive(Clone, Copy, Debug)]
struct Past {
    samples: [f32; 64],
    newest: usize,
}

impl Past {
    const SILENCE: Self = Self { samples: [0.0; 64], newest: 0 };

    fn push(&mut self, sample: f32) {
        self.newest = (self.newest + 1) % 64;
        self.samples[self.newest] = sample;
    }

    /// The sound this many frames ago, up to 62.
    fn at(&self, frames: f32) -> f32 {
        let whole = frames as usize;
        let [later, earlier] = [whole, whole + 1].map(|frames| self.samples[(self.newest + 64 - frames) % 64]);
        later + (earlier - later) * (frames - whole as f32)
    }
}

/// The head of the listener, for one sound.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    /// How the sound came until the last turn, and how it comes after it.
    from: [Ear; 2],
    to: [Ear; 2],
    past: Past,
    /// For each ear the last sample before and after its filter, and the sound after it, which the echoes are made of.
    filters: [[f32; 2]; 2],
    filtered: [Past; 2],
}

impl Head {
    /// Has heard nothing yet.
    pub const SILENT: Self = {
        let ear = Ear { delay: 0.0, high: 1.0, echoes: [0.0; 5] };
        Self { from: [ear; 2], to: [ear; 2], past: Past::SILENCE, filters: [[0.0; 2]; 2], filtered: [Past::SILENCE; 2] }
    };

    /// Lets the sound come from this direction: how far to the right, up and ahead it is.
    pub fn face(&mut self, toward: [f32; 3]) {
        self.to = [-1.0, 1.0].map(|side| Ear::new(toward, side));
        self.from = self.to;
    }

    /// Goes over to another direction, from what is heard after this share of the last change.
    pub fn turn(&mut self, toward: [f32; 3], share: f32) {
        let now = std::array::from_fn(|ear| Ear::blend(&self.from[ear], &self.to[ear], share));
        self.face(toward);
        self.from = now;
    }

    /// Changes the frames of a sound to what the ears hear. `share` says for each frame how much of the last turn is done.
    pub fn listen(&mut self, frames: &mut [[f32; 2]], share: impl Fn(usize) -> f32) {
        if share(0) == 1.0 {
            self.from = self.to;
        }
        let is_turning = self.from != self.to;
        // The edge of the filter lies where the waves are about as long as the head is wide.
        let k = 1.0 / RADIUS;
        for (index, frame) in frames.iter_mut().enumerate() {
            self.past.push((frame[0] + frame[1]) / 2.0);
            for (side, out) in frame.iter_mut().enumerate() {
                let mut ear = self.to[side];
                if is_turning {
                    ear = Ear::blend(&self.from[side], &ear, share(index));
                }
                let sound = self.past.at(ear.delay);
                let [last, last_out] = self.filters[side];
                let filtered = ((ear.high + k) * sound + (k - ear.high) * last + (1.0 - k) * last_out) / (1.0 + k);
                self.filters[side] = [sound, filtered];
                let past = &mut self.filtered[side];
                past.push(filtered);
                let echoes = ECHOES.iter().zip(ear.echoes).map(|((strength, _), delay)| strength * past.at(delay));
                *out = filtered + echoes.sum::<f32>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: [f32; 3] = [1.0, 0.0, 0.0];
    const AHEAD: [f32; 3] = [0.0, 0.0, 1.0];
    const BEHIND: [f32; 3] = [0.0, 0.0, -1.0];

    fn hear(toward: [f32; 3], sound: impl Iterator<Item = f32>) -> Vec<[f32; 2]> {
        let mut head = Head::SILENT;
        head.face(toward);
        let mut frames: Vec<[f32; 2]> = sound.map(|sample| [sample; 2]).collect();
        head.listen(&mut frames, |_| 1.0);
        frames
    }

    /// How strong a tone reaches the ears.
    fn strength(toward: [f32; 3], hertz: f32) -> [f32; 2] {
        let tone = (0..9600).map(|time| (std::f32::consts::TAU * hertz * time as f32 / RATE as f32).sin());
        let heard = hear(toward, tone);
        [0, 1].map(|ear| heard[4800..].iter().map(|frame| frame[ear].abs()).fold(0.0, f32::max))
    }

    #[test]
    fn a_sound_from_the_side_reaches_the_far_ear_later() {
        let heard = hear(RIGHT, (0..100).map(|time| if time == 0 { 1.0 } else { 0.0 }));
        let first = |ear: usize| heard.iter().position(|frame| frame[ear].abs() > 1e-3).expect("it is heard");
        // Once the radius and a quarter of the way around: 0.66 ms.
        assert_eq!((first(1), first(0)), (0, (RADIUS * (1.0 + FRAC_PI_2)) as usize));
        let heard = hear(AHEAD, (0..100).map(|time| if time == 0 { 1.0 } else { 0.0 }));
        assert!(heard.iter().all(|frame| frame[0] == frame[1]), "from ahead both ears hear the same");
    }

    #[test]
    fn the_head_is_in_the_way_of_high_tones_only() {
        for toward in [RIGHT, AHEAD, BEHIND, [-0.6, 0.0, 0.8], [0.0, 1.0, 0.0]] {
            for ear in strength(toward, 60.0) {
                assert!((ear - 1.0).abs() < 0.05, "a low tone from {toward:?} has {ear}");
            }
        }
        let mean = |toward, ear: usize| {
            (0..20).map(|step| strength(toward, 3000.0 + 300.0 * step as f32)[ear]).sum::<f32>() / 20.0
        };
        assert!(mean(RIGHT, 1) > 5.0 * mean(RIGHT, 0), "{} and {}", mean(RIGHT, 1), mean(RIGHT, 0));
    }

    #[test]
    fn ahead_behind_and_above_sound_different() {
        let spectrum = |toward| [2000.0, 4000.0, 6000.0, 8000.0, 10_000.0].map(|hertz| strength(toward, hertz)[0]);
        let far_apart = |a: [f32; 5], b: [f32; 5]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let [ahead, behind, above] = [AHEAD, BEHIND, [0.0, 1.0, 0.0]].map(spectrum);
        assert!(far_apart(ahead, behind) > 0.3 && far_apart(ahead, above) > 0.3 && far_apart(behind, above) > 0.3);
    }

    #[test]
    fn a_turn_makes_no_click() {
        let mut head = Head::SILENT;
        head.face(RIGHT);
        let mut last = [0.0_f32; 2];
        let mut steepest = 0.0_f32;
        for round in 0..40_usize {
            let tone = |time: usize| (std::f32::consts::TAU * 300.0 * (480 * round + time) as f32 / RATE as f32).sin();
            let mut frames: [[f32; 2]; 480] = std::array::from_fn(|time| [tone(time); 2]);
            let angle = round as f32 * 0.3;
            head.turn([angle.cos(), 0.0, angle.sin()], 1.0);
            head.listen(&mut frames, |index| index as f32 / 480.0);
            for frame in frames {
                if round > 0 {
                    steepest = steepest.max((frame[0] - last[0]).abs()).max((frame[1] - last[1]).abs());
                }
                last = frame;
            }
        }
        // The tone itself changes by 0.04 from frame to frame.
        assert!(steepest < 0.08, "a jump of {steepest}");
    }
}
