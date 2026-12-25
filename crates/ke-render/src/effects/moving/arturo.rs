use std::f64::consts::PI;

use ke_math::real;

use super::spread;
use crate::effects::STEP;
use crate::effects::random::Random;

/// Waves that run into each other and never fade. The original calls them `arturo`.
///
/// They change now and then, and the picture goes over from one state to the next in between. How fast that is depends on the
/// number of pictures a second in the original; here it is always as with 60.
#[derive(Debug)]
pub(super) struct Arturo {
    size: [usize; 2],
    speed: f32,
    /// From -127 to 128.
    now: Vec<f32>,
    before: Vec<f32>,
    /// How far the picture is on the way from `before` to `now`.
    share: f32,
    /// The time since the last turn.
    clock: f32,
    /// The number of the last turn among three.
    turn: u8,
}

impl Arturo {
    /// Rings around the middle that have run for two rounds (K1 0x00460560).
    pub(super) fn new(size: [usize; 2], speed: f32, random: &mut Random) -> Self {
        let [width, height] = size;
        let ring = |x: usize, y: usize| {
            let [across, down] = [(x, width), (y, height)].map(|(at, side)| 2.0 * at as f64 / side as f64 - 1.0);
            (real::sin((1.0 - (across * across + down * down).sqrt()) * PI) * 127.0) as f32
        };
        let now = (0..height).flat_map(|y| (0..width).map(move |x| ring(x, y))).collect();
        let mut waves = Self { size, speed, now, before: vec![0.0; width * height], share: 0.0, clock: 0.0, turn: 2 };
        waves.roll(random);
        waves.roll(random);
        waves
    }

    /// Lets a step go by, and says whether there is another picture after it (K1 0x00462520).
    ///
    /// The original spreads the work over three turns: with the first the waves go on, with the last the picture is there.
    pub(super) fn step(&mut self, random: &mut Random) -> bool {
        /// How many seconds a turn takes.
        const TURN: f32 = 0.03;
        self.clock += STEP;
        if self.clock <= TURN {
            return false;
        }
        self.clock -= (self.clock / TURN).floor() * TURN;
        self.turn = (self.turn + 1) % 3;
        if self.turn == 0 {
            self.share += STEP * self.speed * 1.5;
            if self.share > 1.0 {
                self.roll(random);
                self.share -= self.share.ceil() - 1.0;
            }
        }
        self.turn == 2
    }

    /// Every cell becomes half the sum of the four around it without what it was before, and a drop falls on one
    /// (K1 0x00460690).
    fn roll(&mut self, random: &mut Random) {
        let [width, height] = self.size;
        let drop = [random.below(width as i32) as usize, random.below(height as i32) as usize];
        let mut next = Vec::with_capacity(self.now.len());
        for y in 0..height {
            let row = |y: usize| &self.now[y % height * width..][..width];
            let (above, here, below) = (row(y + height - 1), row(y), row(y + 1));
            for x in 0..width {
                let around = [here[(x + width - 1) % width], here[(x + 1) % width], above[x], below[x]];
                let around: f64 = around.into_iter().map(f64::from).sum();
                let mut wave = around * 0.5 - f64::from(self.before[y * width + x]);
                if [x, y] == drop {
                    wave += f64::from(random.below(256) - 128);
                }
                next.push(((wave + 127.0).clamp(0.0, 255.0) - 127.0) as f32);
            }
        }
        self.before = std::mem::replace(&mut self.now, next);
    }

    /// The waves over every pixel of a picture.
    pub(super) fn heights(&self, size: [usize; 2]) -> Vec<u8> {
        let between = |(before, now): (&f32, &f32)| before * (1.0 - self.share) + now * self.share + 127.0;
        let cells: Vec<f32> = self.before.iter().zip(&self.now).map(between).collect();
        spread(&cells, self.size, size, |height| height.round_ties_even() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn assert_near(cells: &[f32], expected: [(usize, f32); 6]) {
        for (at, value) in expected {
            assert!((cells[at] - value).abs() < 0.01, "cell {at} is {} and not {value}", cells[at]);
        }
    }

    /// The numbers are those of the C++ engine for the same seed.
    #[test]
    fn waves_start_as_rings_and_run_on() {
        let mut random = Random::new(0x1234);
        let mut waves = Arturo::new([16, 12], 6.0, &mut random);
        let places = [0, 5, 19, 85, 123, 191];
        let expect = |values: [f32; 6]| std::array::from_fn(|at| (places[at], values[at]));
        assert_near(&waves.now, expect([-127.0, 86.680_984, -33.203_98, 128.0, 128.0, -127.0]));
        assert_near(&waves.before, expect([-127.0, 4.824_371, -34.888_64, 128.0, 128.0, -127.0]));
        (0..40).for_each(|_| waves.roll(&mut random));
        assert_near(&waves.now, expect([35.651_26, -66.408_5, -67.907_12, -15.926_857, -40.221_207, 2.901_459]));
        assert_near(&waves.before, expect([-88.438_54, -41.093_414, -101.269_9, -96.130_44, -110.518_27, -81.973_175]));
    }

    #[test]
    fn a_raised_cell_gives_itself_to_those_around_it() {
        let mut random = Random::new(1);
        let mut waves = Arturo::new([16, 16], 1.0, &mut random);
        waves.now.fill(0.0);
        waves.before.fill(0.0);
        waves.now[5 * 16 + 5] = 40.0;
        // The drop of this seed falls elsewhere.
        waves.roll(&mut random);
        assert_eq!([waves.now[5 * 16 + 5], waves.now[5 * 16 + 6], waves.now[4 * 16 + 5]], [0.0, 20.0, 20.0]);
        assert_eq!(waves.before[5 * 16 + 5], 40.0);
    }

    #[test]
    fn eleven_pictures_a_second_go_over_into_each_other() {
        let mut random = Random::new(1);
        let mut waves = Arturo::new([16, 16], 1.0, &mut random);
        let start = waves.now.clone();
        let pictures: Vec<usize> = (1..=60).filter(|_| waves.step(&mut random)).collect();
        assert_eq!(pictures.len(), 11);
        assert_eq!(pictures[..3], [6, 11, 17], "a turn is over after 0.03 s, and every third shows");
        // Of the 33 turns, eleven were first ones. Each takes the picture a step and a half on.
        assert!((waves.share - 11.0 * 1.5 / 60.0).abs() < 1e-5, "{}", waves.share);
        assert_eq!(waves.now, start, "they roll on when the picture has arrived");
        waves.share = 0.0;
        let heights = waves.heights([16, 16]);
        assert_eq!(f32::from(heights[3]), (waves.before[3] + 127.0).round());
    }

    #[test]
    fn fast_waves_roll_once_for_a_picture() {
        let mut random = Random::new(1);
        let mut waves = Arturo::new([4, 4], 100.0, &mut random);
        (0..2).for_each(|_| assert!(!waves.step(&mut random)));
        assert!((waves.share - 0.5).abs() < 1e-5, "two and a half: {}", waves.share);
    }
}
