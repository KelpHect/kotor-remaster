use std::f32::consts::{PI, TAU};

use super::{coarse_cos, spread};
use crate::effects::STEP;
use crate::effects::random::Random;

/// A surface whose cells pull each other up and down. Another drop falls on it every time.
#[derive(Debug)]
pub(super) struct Water {
    size: [usize; 2],
    speed: f32,
    /// From 40 to 215. Calm water is at 127.
    heights: Vec<f32>,
    /// How fast the heights grow.
    rises: Vec<f32>,
    /// Two angles, by which the pull of the corners changes: how much it swings, and which of them pull more.
    swing: f32,
    drift: f32,
    /// The water rests in every other step.
    rests: bool,
}

/// The height of calm water.
const CALM: f32 = 127.0;

impl Water {
    /// Calm water (K1 0x0045ff40).
    pub(super) fn new(size: [usize; 2], speed: f32) -> Self {
        let cells = size[0] * size[1];
        let (heights, rises) = (vec![CALM; cells], vec![0.0; cells]);
        Self { size, speed, heights, rises, swing: 0.0, drift: 0.0, rests: true }
    }

    /// Lets a step go by, and says whether there is another picture after it (K1 0x00461820).
    pub(super) fn step(&mut self, random: &mut Random) -> bool {
        self.rests = !self.rests;
        if !self.rests {
            self.roll(STEP * self.speed);
            self.drop(random);
            self.hold();
        }
        !self.rests
    }

    /// Lets the cells pull at each other for a time.
    fn roll(&mut self, time: f32) {
        let turned = |angle: f32| if angle > TAU { angle - TAU } else { angle };
        self.swing = turned(self.swing + time);
        self.drift = turned(self.drift + time * 0.05);
        let pull = coarse_cos(self.swing) * 0.25 + 0.2;
        let lean = coarse_cos(self.drift);
        let corner = |eighths: f32| coarse_cos(lean - eighths * PI / 4.0) * pull + 0.5;
        let pulls = [[corner(1.0), 1.0, corner(3.0)], [1.0, 0.0, 1.0], [corner(7.0), 1.0, corner(5.0)]];
        let [width, height] = self.size;
        let time = f64::from(time);
        let mut next = Vec::with_capacity(self.heights.len());
        for y in 0..height {
            let rows = [y + height - 1, y, y + 1].map(|y| &self.heights[y % height * width..][..width]);
            for x in 0..width {
                let here = f64::from(rows[1][x]) - f64::from(CALM);
                let columns = [(x + width - 1) % width, x, (x + 1) % width];
                let mut force = 0.0;
                for (row, pulls) in rows.iter().zip(&pulls) {
                    for (column, pull) in columns.iter().zip(pulls) {
                        force += (f64::from(row[*column]) - f64::from(CALM) - here) * f64::from(*pull);
                    }
                }
                let rise = &mut self.rises[y * width + x];
                // It loses a fortieth of its speed in a second.
                let more = (force - f64::from(0.025_f32) * f64::from(*rise)) * time;
                next.push(((0.5 * more + f64::from(*rise)) * time + here) as f32);
                *rise = (more + f64::from(*rise)) as f32;
            }
        }
        self.heights = next.into_iter().map(|height| height + CALM).collect();
    }

    /// Something falls into the water.
    fn drop(&mut self, random: &mut Random) {
        let [row, column] = [self.size[1], self.size[0]].map(|side| random.below(side as i32) as usize);
        self.rises[row * self.size[0] + column] += random.below(127) as f32;
    }

    /// Stops the water where it gets too high or too low.
    fn hold(&mut self) {
        for (height, rise) in self.heights.iter_mut().zip(&mut self.rises) {
            let held = height.clamp(40.0, 215.0);
            if held != *height {
                (*height, *rise) = (held, 0.0);
            }
        }
    }

    /// The water over every pixel of a picture.
    pub(super) fn heights(&self, size: [usize; 2]) -> Vec<u8> {
        smooth(&spread(&self.heights, self.size, size, |height| height as u8), size)
    }
}

/// Half of every height and an eighth of each of the four around it, all without their fractions (K1 0x0045ea70).
fn smooth(heights: &[u8], [width, height]: [usize; 2]) -> Vec<u8> {
    let row = |y: usize| &heights[y % height * width..][..width];
    let mut smooth = Vec::with_capacity(heights.len());
    for y in 0..height {
        let (above, here, below) = (row(y + height - 1), row(y), row(y + 1));
        smooth.extend((0..width).map(|x| {
            let around = [above[x], here[(x + width - 1) % width], here[(x + 1) % width], below[x]];
            here[x] / 2 + around.into_iter().map(|height| height / 8).sum::<u8>()
        }));
    }
    smooth
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [usize; 6] = [0, 5, 19, 85, 123, 255];

    /// The numbers are those of the C++ engine for the same seed.
    #[test]
    fn drops_stir_up_calm_water() {
        let mut random = Random::new(0x1234);
        let mut water = Water::new([16, 16], 4.0);
        // It gets its rings at the start there too, before the first drop.
        let steps = |water: &mut Water, random: &mut Random, count: usize| {
            (0..count * 2).for_each(|_| assert_eq!(water.step(random), !water.rests));
        };
        steps(&mut water, &mut random, 1);
        assert_eq!(PLACES.map(|at| water.heights[at]), [CALM; 6]);
        steps(&mut water, &mut random, 9);
        let expected = [127.056_31, 127.0, 127.000_01, 127.004_84, 127.005_34, 127.056_06];
        let near = |cells: &[f32], expected: [f32; 6], most: f32| {
            let cells = PLACES.map(|at| cells[at]);
            assert!(cells.iter().zip(expected).all(|(cell, expected)| (cell - expected).abs() < most), "{cells:?}");
        };
        near(&water.heights, expected, 1e-4);
        near(&water.rises, [0.552_753, 0.0, 119.000_145, 0.049_873, 0.053_021, 0.548_346], 1e-4);
        steps(&mut water, &mut random, 90);
        near(&water.heights, [209.075_4, 189.670_6, 186.578_2, 171.440_1, 189.751_7, 193.078_1], 0.05);
        near(&water.rises, [-1.698_9, -45.152_6, -32.731_5, 13.437_9, -6.915_1, 28.589_7], 0.05);
    }

    #[test]
    fn a_raised_cell_sinks_and_lifts_those_around_it() {
        let mut water = Water::new([8, 8], 4.0);
        water.roll(1.0 / 15.0);
        assert_eq!(water.heights, [CALM; 64], "calm water stays calm");
        water.heights[4 * 8 + 4] = 200.0;
        water.roll(1.0 / 15.0);
        assert!(water.heights[4 * 8 + 4] < 200.0 && water.heights[4 * 8 + 5] > 127.05, "{:?}", &water.heights[32..40]);
        assert_eq!(water.heights[0], CALM);
    }

    #[test]
    fn water_stops_at_its_highest_and_lowest() {
        let mut water = Water::new([4, 1], 1.0);
        water.heights.copy_from_slice(&[10.0, 40.0, 215.0, 216.0]);
        water.rises.fill(3.0);
        water.hold();
        assert_eq!((water.heights, water.rises), (vec![40.0, 40.0, 215.0, 215.0], vec![0.0, 3.0, 3.0, 0.0]));
    }

    #[test]
    fn heights_are_smoothed() {
        // As in the C++ test `water_smooth`.
        let mut spot = [0; 64];
        spot[3 * 8 + 3] = 200;
        let smooth = smooth(&spot, [8, 8]);
        assert_eq!([smooth[3 * 8 + 3], smooth[3 * 8 + 4], smooth[2 * 8 + 3], smooth[2 * 8 + 2]], [100, 25, 25, 0]);
        assert_eq!(super::smooth(&[255; 4], [2, 2]), [127 + 4 * 31; 4]);
    }
}
