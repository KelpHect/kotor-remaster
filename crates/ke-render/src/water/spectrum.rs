use ke_math::Vec2;
use ke_math::real::{atan2, cos, exp, ln, pow, sin_cos};

use super::{Swell, Wind};

/// How high the waves of every length and direction are.
///
/// Wind raises waves as the measurements of JONSWAP have it: their height and length follow from its speed and from the way
/// it has blown over water. Shallow water holds less of the long ones (Texel, Marsen and Arsloe). They run around the
/// direction of the wind, the short ones less strictly than the long ones (Donelan and Banner). A swell is a narrow band of
/// long waves beside them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spectrum {
    pub(super) wind: Wind,
    pub(super) swell: Option<Swell>,
    /// How deep the water is, in metres.
    pub(super) depth: f32,
}

/// Metres per second squared.
const GRAVITY: f64 = 9.81;

/// The surface tension of water by its density, in m³/s². It drives ripples shorter than 2 cm.
const TENSION: f64 = 7.4e-5;

/// Everything repeats after this many seconds. A phase stays exact however long the game has run.
pub(super) const PERIOD: f32 = 2048.0;

impl Spectrum {
    /// How quickly a wave with `number` radians per metre swings, in radians per second.
    pub(super) fn frequency(&self, number: f64) -> f64 {
        let deep = GRAVITY * number + TENSION * number * number * number;
        (deep * tanh(number * f64::from(self.depth))).sqrt()
    }

    /// The part of the squared height that waves around the wave vector `k` have, per square of it: m⁴.
    pub(super) fn density(&self, k: [f64; 2]) -> f64 {
        let number = k[0].hypot(k[1]);
        if number < 1e-6 {
            return 0.0;
        }
        let frequency = self.frequency(number);
        // How quickly the frequency grows with the wave number.
        let depth = f64::from(self.depth);
        let still = tanh(number * depth);
        let growth = (GRAVITY + 3.0 * TENSION * number * number) * still
            + (GRAVITY * number + TENSION * number.powi(3)) * depth * (1.0 - still * still);
        let growth = growth / (2.0 * frequency);
        let direction = atan2(k[1], k[0]);
        let mut energy = self.of_wind(frequency, direction);
        if let Some(swell) = &self.swell {
            energy += of_swell(swell, frequency, direction);
        }
        energy * growth / number
    }

    /// The energy of the waves that the wind raises, per frequency and direction.
    fn of_wind(&self, frequency: f64, direction: f64) -> f64 {
        let speed = f64::from(self.wind.speed).max(0.05);
        let fetch = f64::from(self.wind.fetch) * 1000.0;
        // A sea stops growing when its waves run as fast as the wind (Pierson and Moskowitz).
        let peak = (22.0 * pow(GRAVITY * GRAVITY / (speed * fetch), 1.0 / 3.0)).max(0.855 * GRAVITY / speed);
        let scale = (0.076 * pow(speed * speed / (fetch * GRAVITY), 0.22)).max(0.0081);
        let ratio = frequency / peak;
        let width = if ratio <= 1.0 { 0.07 } else { 0.09 };
        // The peak is sharp while the sea is young: when its longest waves still run slower than the wind.
        let youth = speed * peak / GRAVITY;
        let sharpest = (1.7 + 6.0 * ln(youth) / std::f64::consts::LN_10).clamp(1.0, 3.3);
        let steeper = pow(sharpest, exp(-(ratio - 1.0) * (ratio - 1.0) / (2.0 * width * width)));
        let height = scale * GRAVITY * GRAVITY / frequency.powi(5) * exp(-1.25 / ratio.powi(4)) * steeper;
        let sharpness = match ratio {
            ..0.95 => 2.61 * pow(ratio.max(0.56), 1.3),
            ..1.6 => 2.28 * pow(ratio, -1.3),
            _ => pow(10.0, -0.4 + 0.8393 * exp(-0.567 * ln(ratio * ratio))),
        };
        height * self.held_by_depth(frequency) * spread(sharpness, direction, self.wind.direction)
    }

    /// The share of its energy that a wave keeps in shallow water.
    fn held_by_depth(&self, frequency: f64) -> f64 {
        let scaled = frequency * (f64::from(self.depth) / GRAVITY).sqrt();
        match scaled {
            ..1.0 => 0.5 * scaled * scaled,
            ..2.0 => 1.0 - 0.5 * (2.0 - scaled) * (2.0 - scaled),
            _ => 1.0,
        }
    }
}

/// The energy of a swell, per frequency and direction.
fn of_swell(swell: &Swell, frequency: f64, direction: f64) -> f64 {
    let middle = (GRAVITY * std::f64::consts::TAU / f64::from(swell.length)).sqrt();
    let width = 0.07 * middle;
    let distance = (frequency - middle) / width;
    // The height of the higher third of the waves is four times the deviation from the rest level.
    let variance = f64::from(swell.height).powi(2) / 16.0;
    let band = exp(-0.5 * distance * distance) / (width * std::f64::consts::TAU.sqrt());
    variance * band * spread(7.0, direction, swell.direction)
}

/// How much of the energy runs into a direction, when most goes to `middle`, in degrees. Over all directions it is 1.
fn spread(sharpness: f64, direction: f64, middle: f32) -> f64 {
    let turn = std::f64::consts::TAU;
    let away = (direction - f64::from(middle.to_radians())).rem_euclid(turn);
    let away = if away > turn * 0.5 { away - turn } else { away };
    let across = 1.0 / cosh(sharpness * away);
    sharpness / (2.0 * tanh(sharpness * std::f64::consts::PI)) * across * across
}

fn cosh(x: f64) -> f64 {
    (exp(x) + exp(-x)) * 0.5
}

fn tanh(x: f64) -> f64 {
    if x > 20.0 {
        1.0
    } else {
        let down = exp(-2.0 * x);
        (1.0 - down) / (1.0 + down)
    }
}

/// One square of the sea that repeats, with the waves of one range of lengths.
///
/// A sea needs several, because a square of any one size has too few points for both swell and ripples. Their sizes have no
/// common measure and each is turned another way, so that together they don't repeat where anybody could see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cascade {
    /// The side of the square in metres.
    pub(super) size: f32,
    /// How far it is turned against the axes of the area, in radians.
    pub(super) turn: f32,
    /// The shortest and the longest waves in it, in metres.
    pub(super) lengths: [f32; 2],
}

impl Cascade {
    /// Points along a side.
    pub(super) const POINTS: usize = 256;

    /// The squares of a sea.
    pub(super) const SEA: [Self; 4] = [
        Self { size: 631.0, turn: 0.31, lengths: [10.0, 400.0] },
        Self { size: 131.0, turn: -0.52, lengths: [2.6, 10.0] },
        Self { size: 27.1, turn: 1.07, lengths: [0.6, 2.6] },
        Self { size: 5.3, turn: -0.19, lengths: [0.06, 0.6] },
    ];

    /// The squares of an area without a sea: its waters are too small for long waves.
    pub(super) const POND: [Self; 2] =
        [Self { size: 31.7, turn: 0.43, lengths: [0.7, 8.0] }, Self { size: 5.3, turn: -0.29, lengths: [0.06, 0.7] }];

    /// The wave vector of a point of the transformed square, in the axes of the area. `None` when its waves aren't in this
    /// cascade.
    pub(super) fn wave_vector(&self, column: usize, row: usize) -> Option<[f64; 2]> {
        let signed = |index: usize| {
            let half = Self::POINTS / 2;
            if index < half { index as f64 } else { index as f64 - Self::POINTS as f64 }
        };
        let step = std::f64::consts::TAU / f64::from(self.size);
        let (x, y) = (signed(column) * step, signed(row) * step);
        let length = std::f64::consts::TAU / x.hypot(y);
        let [shortest, longest] = self.lengths.map(f64::from);
        let (sin, cos) = sin_cos(f64::from(self.turn));
        (shortest..longest).contains(&length).then_some([x * cos - y * sin, x * sin + y * cos])
    }

    /// The amplitude of every wave at the moment 0: a complex number for the wave vector, and the conjugate of the one for
    /// the opposite vector. The same spectrum always gives the same waves.
    pub(super) fn amplitudes(&self, spectrum: &Spectrum, seed: u32) -> Vec<[f32; 4]> {
        let points = Self::POINTS;
        let step = std::f64::consts::TAU / f64::from(self.size);
        let one = |index: usize| {
            let Some(k) = self.wave_vector(index % points, index / points) else { return [0.0; 2] };
            let deviation = 0.5 * spectrum.density(k).sqrt() * step;
            normal_pair(seed, index as u32).map(|normal| (normal * deviation) as f32)
        };
        let all: Vec<[f32; 2]> = (0..points * points).map(one).collect();
        let opposite = |index: usize| {
            let turned = |index: usize| (points - index) % points;
            all[turned(index / points) * points + turned(index % points)]
        };
        (0..all.len())
            .map(|index| {
                let ([a, b], [c, d]) = (all[index], opposite(index));
                [a, b, c, -d]
            })
            .collect()
    }

    /// How steep the waves of this cascade are that a picture of it with fewer points no longer shows: the mean square of
    /// their slope, for each halving of the points. The surface looks rougher instead.
    pub(super) fn lost_slopes(&self, spectrum: &Spectrum) -> [f32; Self::LEVELS] {
        let step = std::f64::consts::TAU / f64::from(self.size);
        let texel = f64::from(self.size) / Self::POINTS as f64;
        let mut lost = [0.0_f64; Self::LEVELS];
        // The waves of neighbouring points are alike, so every third one is enough.
        for row in (0..Self::POINTS).step_by(3) {
            for column in (0..Self::POINTS).step_by(3) {
                let Some(k) = self.wave_vector(column, row) else { continue };
                let square = k[0] * k[0] + k[1] * k[1];
                let slope = spectrum.density(k) * square * step * step * 9.0;
                for (level, lost) in lost.iter_mut().enumerate() {
                    // What is left of a wave in the mean over a wider texel.
                    let half = square.sqrt() * texel * f64::from(1_u32 << level) * 0.5;
                    let kept = if half < std::f64::consts::PI { cos(half * 0.5).max(0.0) } else { 0.0 };
                    *lost += slope * (1.0 - kept * kept);
                }
            }
        }
        lost.map(|lost| lost as f32)
    }

    /// The sizes in which its picture exists, each with half the points of the one before.
    pub(super) const LEVELS: usize = 7;

    /// The X axis of the square in the area.
    pub(super) fn axis(&self) -> Vec2 {
        Vec2::from_angle(self.turn)
    }

    /// How far its main waves run in a second, in points along its axes.
    pub(super) fn speed(&self, spectrum: &Spectrum) -> Vec2 {
        let length = (self.lengths[0] * self.lengths[1]).sqrt();
        let number = std::f64::consts::TAU / f64::from(length);
        let speed = spectrum.frequency(number) / number;
        let way = Vec2::from_angle(spectrum.wind.direction.to_radians() - self.turn);
        way * (speed as f32 * Self::POINTS as f32 / self.size)
    }

    /// How long the foam of its crests lives, in seconds. Short waves have none.
    pub(super) fn foam_life(&self) -> f32 {
        let longest = self.lengths[1];
        if longest < 2.0 { 0.0 } else { (longest * 0.4).clamp(1.0, 5.0) }
    }
}

/// Two independent numbers with the mean 0 and the deviation 1 (Box and Muller).
fn normal_pair(seed: u32, index: u32) -> [f64; 2] {
    let first = scramble(index ^ seed.wrapping_mul(0x9e37_79b9));
    let second = scramble(first ^ 0x5bd1_e995);
    let share = |bits: u32| (f64::from(bits) + 0.5) / 4_294_967_296.0;
    let radius = (-2.0 * ln(share(first))).sqrt();
    let (sin, cos) = sin_cos(share(second) * std::f64::consts::TAU);
    [radius * cos, radius * sin]
}

/// PCG's output function: neighbouring numbers give unrelated ones.
fn scramble(number: u32) -> u32 {
    let state = number.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sea(speed: f32) -> Spectrum {
        Spectrum { wind: Wind { speed, direction: 30.0, fetch: 1000.0 }, swell: None, depth: 200.0 }
    }

    /// The mean square of the height, over all cascades.
    fn variance(spectrum: &Spectrum, cascades: &[Cascade]) -> f64 {
        let of_one = |(seed, cascade): (usize, &Cascade)| {
            let amplitudes = cascade.amplitudes(spectrum, seed as u32);
            amplitudes.iter().map(|wave| wave.map(|part| f64::from(part).powi(2)).iter().sum::<f64>()).sum::<f64>()
        };
        cascades.iter().enumerate().map(of_one).sum()
    }

    /// Four times the deviation of a full sea is 0.21 U² / g (Pierson and Moskowitz).
    #[test]
    fn waves_are_as_high_as_the_wind_makes_them() {
        for speed in [4.0_f32, 6.0, 8.0] {
            let height = 4.0 * variance(&sea(speed), &Cascade::SEA).sqrt();
            let expected = 0.21 * f64::from(speed).powi(2) / GRAVITY;
            assert!((height / expected - 1.0).abs() < 0.25, "{speed} m/s: {height} m, {expected} m expected");
        }
    }

    #[test]
    fn a_swell_adds_its_own_height() {
        let calm = Spectrum { wind: Wind { speed: 0.5, direction: 0.0, fetch: 1.0 }, swell: None, depth: 200.0 };
        let swell = Swell { height: 1.2, length: 90.0, direction: 45.0 };
        let height = 4.0 * variance(&Spectrum { swell: Some(swell), ..calm }, &Cascade::SEA).sqrt();
        assert!((height - 1.2).abs() < 0.3, "{height}");
    }

    #[test]
    fn a_short_way_over_water_leaves_only_ripples() {
        let pond = Spectrum { wind: Wind { fetch: 0.03, ..sea(4.0).wind }, ..sea(4.0) };
        let height = 4.0 * variance(&pond, &Cascade::POND).sqrt();
        assert!((0.005..0.05).contains(&height), "{height}");
    }

    #[test]
    fn waves_run_with_the_wind() {
        let along = Vec2::from_angle(30_f32.to_radians());
        let at = |way: Vec2| sea(6.0).density([f64::from(way.x) * 0.3, f64::from(way.y) * 0.3]);
        assert!(at(along) > 3.0 * at(along.perp()) && at(along) > 50.0 * at(-along));
        // Over all directions the shares add up to 1.
        for sharpness in [0.8, 2.3, 7.0] {
            let steps = 2000;
            let sum: f64 = (0..steps)
                .map(|step| spread(sharpness, f64::from(step) * std::f64::consts::TAU / f64::from(steps), 30.0))
                .sum();
            assert!((sum * std::f64::consts::TAU / f64::from(steps) - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn the_lengths_of_the_cascades_follow_each_other() {
        for cascades in [&Cascade::SEA[..], &Cascade::POND[..]] {
            for pair in cascades.windows(2) {
                assert_eq!(pair[0].lengths[0], pair[1].lengths[1]);
            }
            for cascade in cascades {
                let texel = cascade.size / Cascade::POINTS as f32;
                assert!(cascade.lengths[0] > 2.8 * texel, "three points at least on the shortest wave: {cascade:?}");
            }
        }
    }

    #[test]
    fn a_coarser_picture_loses_the_slopes_of_short_waves() {
        for cascade in Cascade::SEA {
            let lost = cascade.lost_slopes(&sea(6.0));
            assert!(lost.is_sorted() && lost[0] < 0.4 * lost[6], "{lost:?}");
        }
    }

    #[test]
    fn the_same_sea_has_the_same_waves() {
        let cascade = Cascade::SEA[1];
        assert!(cascade.amplitudes(&sea(5.0), 1) == cascade.amplitudes(&sea(5.0), 1));
        assert!(cascade.amplitudes(&sea(5.0), 1) != cascade.amplitudes(&sea(5.0), 2));
    }
}
