use ke_math::{Quat, Vec2, Vec3};

use super::STEP;
use super::place::unit;
use super::random::Random;

/// The cells of the wind's pattern along a side.
const SIDE: usize = 16;

/// The wind of an area. It bends grass, swings cloth and carries leaves.
///
/// Its strength differs from place to place by a pattern of 16 by 16 cells of a quarter of a metre, which repeats. Every two
/// seconds a new pattern takes over bit by bit.
#[derive(Clone, Debug, PartialEq)]
pub struct Wind {
    /// Where it blows, as long as it is strong (K1 0x00605260).
    wind: Vec3,
    /// How far it turns away from there at most, about the vertical and then about X, in radians.
    turns: [f32; 2],
    pattern: Box<Pattern>,
    next: Box<Pattern>,
    /// How far the next pattern has taken over, from 0 to 1.
    blend: f32,
    seconds: f32,
    gusts: Vec<Gust>,
    random: Random,
}

type Pattern = [f32; SIDE * SIDE];

/// A push in all directions from a point, as an explosion gives it (K1 0x004a6510).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gust {
    /// Where it comes from.
    pub position: Vec3,
    /// How far it reaches along each axis.
    pub radius: f32,
    /// How many seconds it is still there. It doesn't get weaker before that.
    pub seconds: f32,
    /// How strong it is at the point.
    pub strength: f32,
}

impl Wind {
    /// How long a pattern takes to be replaced by the next one, in seconds.
    const CHANGE: f32 = 2.0;

    /// The wind of an area with this `WindPower`: 0 is still air, 1 weak and 2 strong. Every other number is still air, too.
    pub fn new(power: i32, seed: u32) -> Self {
        let (strength, turns) = match power {
            1 => (1.0, [100.0, 3.0]),
            2 => (2.0, [150.0, 5.0]),
            _ => (0.0, [0.0; 2]),
        };
        let mut random = Random::new(seed);
        let [pattern, next] = [pattern(&mut random), pattern(&mut random)];
        Self {
            wind: Vec3::new(1.0, 1.0, 0.0).normalize() * strength,
            turns: turns.map(f32::to_radians),
            pattern,
            next,
            blend: 0.0,
            seconds: 0.0,
            gusts: Vec::new(),
            random,
        }
    }

    /// Lets a step go by (K1 0x004a5e30).
    pub fn step(&mut self) {
        self.seconds += STEP;
        if self.seconds > Self::CHANGE {
            std::mem::swap(&mut self.pattern, &mut self.next);
            self.next = pattern(&mut self.random);
            self.seconds = 0.0;
        }
        self.blend = self.seconds / Self::CHANGE;
        self.gusts.retain_mut(|gust| {
            gust.seconds -= STEP;
            gust.seconds >= 0.0
        });
    }

    /// Adds a gust.
    pub fn push(&mut self, gust: Gust) {
        self.gusts.push(gust);
    }

    /// The wind at a point during `seconds`, together with the gusts, whose push doesn't depend on the time (K1 0x004a6050).
    pub fn during(&self, point: Vec3, seconds: f32) -> Vec3 {
        let push = self.gusts_at(point);
        if self.is_still() && push == Vec3::ZERO { Vec3::ZERO } else { self.blow(point, seconds, push) }
    }

    /// The wind without gusts on every square metre of four by four, first by Y and then by X. It repeats beyond them
    /// (K1 0x004a5950).
    pub(crate) fn square_metres(&self) -> [Vec2; 16] {
        std::array::from_fn(|cell| {
            let point = Vec3::new((cell / 4) as f32, (cell % 4) as f32, 0.0);
            if self.is_still() { Vec2::ZERO } else { self.blow(point, 1.0, Vec3::ZERO).truncate() }
        })
    }

    /// How strongly it blows at most, without gusts.
    pub(crate) fn strength(&self) -> f32 {
        self.wind.length()
    }

    /// Whether nothing moves anywhere: there is neither wind nor a gust.
    pub fn is_calm(&self) -> bool {
        self.is_still() && self.gusts.is_empty()
    }

    fn is_still(&self) -> bool {
        self.wind == Vec3::ZERO
    }

    /// What the gusts do at a point. The distance is the largest of those along the axes (K1 0x004a5c80).
    pub(crate) fn gusts_at(&self, point: Vec3) -> Vec3 {
        let pushes = self.gusts.iter().filter_map(|gust| {
            let way = point - gust.position;
            let distance = way.abs().max_element();
            (distance < gust.radius).then(|| unit(way) * ((gust.radius - distance) / gust.radius * gust.strength))
        });
        pushes.sum()
    }

    fn blow(&self, point: Vec3, scale: f32, push: Vec3) -> Vec3 {
        let cell = |along: f32| ((along as i32).wrapping_mul(4).unsigned_abs() % SIDE as u32) as usize;
        let (x, y) = (cell(point.x), cell(point.y));
        let here = self.pattern_at(x * SIDE + y);
        let across = self.pattern_at(y * SIDE + x);
        let turn = |pattern: f32, most: f32| (2.0 * pattern * most - most) * 0.5;
        let [flat, steep] = [coarse_turn(turn(here, self.turns[0])), coarse_turn(turn(across, self.turns[1]))];
        let turn = Quat::from_xyzw(flat.1 * steep.0, steep.0 * flat.0, steep.1 * flat.0, steep.1 * flat.1);
        turn * (self.wind * (here * scale) + push)
    }

    fn pattern_at(&self, cell: usize) -> f32 {
        self.next[cell] * self.blend + (1.0 - self.blend) * self.pattern[cell]
    }
}

/// Squares of 16, 8, 4, 2 and 1 cells on top of each other, each with a random height of up to half a thousandth of its size
/// (K1 0x004a57c0).
fn pattern(random: &mut Random) -> Box<Pattern> {
    let mut pattern = Box::new([0.0; SIDE * SIDE]);
    for size in [16, 8, 4, 2, 1] {
        let highest = 500 / (SIDE / size) as i32;
        for square in 0..(SIDE / size).pow(2) {
            let (row, column) = (square / (SIDE / size) * size, square % (SIDE / size) * size);
            let height = random.below(highest) as f32 * 0.001;
            for cell in 0..size * size {
                pattern[(row + cell / size) * SIDE + column + cell % size] += height;
            }
        }
    }
    pattern
}

/// The sine and the cosine of an angle as the original has them: from tables with 32 steps in a circle (K1 0x004aadf0,
/// 0x004aae30).
pub(crate) fn coarse_turn(angle: f32) -> (f32, f32) {
    /// The cosines of the first quarter.
    const QUARTER: [f32; 9] =
        [1.0, 0.980_785_25, 0.923_879_5, 0.831_469_6, 0.707_106_77, 0.555_570_25, 0.382_683_43, 0.195_090_32, 0.0];
    let step = (angle * 5.092_958).round_ties_even() as i32;
    let cosine = |step: i32| match step & 31 {
        step @ 0..=8 => QUARTER[step as usize],
        step @ 9..=16 => -QUARTER[16 - step as usize],
        step @ 17..=24 => -QUARTER[step as usize - 16],
        step => QUARTER[32 - step as usize],
    };
    (cosine(step - 8), cosine(step))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_go_round_in_32_steps() {
        for step in -40..80 {
            let angle = step as f32 * std::f32::consts::TAU / 32.0;
            let (sine, cosine) = coarse_turn(angle + 0.09);
            assert!((sine - angle.sin()).abs() < 1e-6 && (cosine - angle.cos()).abs() < 1e-6, "step {step}");
        }
    }

    #[test]
    fn still_air_stays_still_and_a_pattern_has_a_mean_of_half_its_height() {
        let mut calm = Wind::new(0, 1);
        calm.step();
        assert!(calm.is_calm());
        assert_eq!(calm.during(Vec3::new(3.0, 7.0, 0.0), 1.0), Vec3::ZERO);
        let mean = calm.pattern.iter().sum::<f32>() / 256.0;
        // The highest of all squares is 0.499 + 0.249 + 0.124 + 0.061 + 0.030.
        assert!(
            calm.pattern.iter().all(|height| (0.0..0.963).contains(height)) && (0.1..0.9).contains(&mean),
            "{mean}"
        );
        // The first two numbers that srand(1) starts with are those of the largest square and of the first of size 8.
        assert!(calm.pattern[255] >= 41.0 * 0.001);
    }

    #[test]
    fn wind_blows_along_the_diagonal_and_turns() {
        let mut wind = Wind::new(1, 7);
        let points = (0..64).map(|i| Vec3::new((i % 8) as f32, (i / 8) as f32, 0.0));
        for point in points.clone() {
            let blow = wind.during(point, 1.0);
            let half = wind.during(point, 0.5);
            assert!(blow.length() < 1.0 && half.distance(blow * 0.5) < 1e-6, "{blow:?}");
            // At most 100 degrees to either side, and the tables round that to the next 11.25.
            let angle = blow.normalize().angle_between(Vec3::new(1.0, 1.0, 0.0)).to_degrees();
            assert!(angle < 111.3, "{blow:?} leaves the diagonal by {angle} degrees");
        }
        let before: Vec<Vec3> = points.clone().map(|point| wind.during(point, 1.0)).collect();
        (0..180).for_each(|_| wind.step());
        assert!(points.zip(before).any(|(point, before)| wind.during(point, 1.0) != before), "the pattern changes");
    }

    #[test]
    fn a_gust_pushes_by_the_largest_distance_along_an_axis_until_its_time_is_over() {
        // The values of the C++ test `point_wind_by_largest_axis_004a5c80`.
        let mut wind = Wind::new(0, 1);
        wind.push(Gust { position: Vec3::ZERO, radius: 10.0, seconds: 1.0, strength: 1.0 });
        let push = wind.gusts_at(Vec3::new(1.5, 1.5, 0.0));
        assert!(
            (push.x - 0.85 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4
                && (push.y - push.x).abs() < 1e-6
                && push.z == 0.0,
            "{push:?}"
        );
        assert_eq!(wind.gusts_at(Vec3::new(0.0, 10.0, 0.0)), Vec3::ZERO, "at the edge");
        assert!(!wind.is_calm());
        (0..58).for_each(|_| wind.step());
        assert_ne!(wind.gusts_at(Vec3::ONE), Vec3::ZERO);
        (0..4).for_each(|_| wind.step());
        assert!(wind.is_calm(), "a second has 60 steps");
    }

    #[test]
    fn the_same_seed_gives_the_same_wind() {
        let run = |seed| {
            let mut wind = Wind::new(1, seed);
            (0..500).for_each(|_| wind.step());
            wind
        };
        assert_eq!(run(5), run(5));
        assert_ne!(run(5), run(6));
    }
}
