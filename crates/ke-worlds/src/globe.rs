use std::f32::consts::{PI, TAU};

use ke_jobs::Workers;
use ke_math::Vec3;

/// One value for every point of a sphere, in rows from the north pole, with longitude 0 in the middle column.
#[derive(Clone, Debug)]
pub(crate) struct Globe<T> {
    /// Sine and cosine of the longitude of every column: they are what takes the time.
    turns: Vec<(f32, f32)>,
    pub(crate) height: usize,
    pub(crate) values: Vec<T>,
}

impl<T: Copy + Send + Sync> Globe<T> {
    pub(crate) fn new(height: usize, value: T) -> Self {
        let width = height * 2;
        let turns = (0..width).map(|column| (((column as f32 + 0.5) / width as f32 - 0.5) * TAU).sin_cos()).collect();
        Self { turns, height, values: vec![value; height * width] }
    }

    pub(crate) fn width(&self) -> usize {
        self.height * 2
    }

    /// Computes every value anew from its direction and what it was.
    pub(crate) fn change(&mut self, workers: &Workers, work: impl Fn(Vec3, &mut T) + Sync) {
        let (width, height) = (self.width(), self.height);
        let mut rows: Vec<(usize, &mut [T])> = self.values.chunks_mut(width).enumerate().collect();
        workers.for_each(&mut rows, |(row, values)| {
            let latitude = latitude(height, *row).sin_cos();
            for (turn, value) in self.turns.iter().zip(values.iter_mut()) {
                work(direction(latitude, *turn), value);
            }
        });
    }

    /// Goes to every value within an angle of a point.
    pub(crate) fn around(&mut self, workers: &Workers, center: Vec3, reach: f32, work: impl Fn(Vec3, &mut T) + Sync) {
        let (width, height) = (self.width(), self.height);
        let latitude = center.z.clamp(-1.0, 1.0).asin();
        let row_of = |latitude: f32| (0.5 - latitude / PI) * height as f32 - 0.5;
        let first = row_of(latitude + reach).ceil().max(0.0) as usize;
        let last = (row_of(latitude - reach).floor().max(0.0) as usize).min(height - 1);
        if first > last {
            return;
        }
        let middle = (center.y.atan2(center.x) / TAU + 0.5) * width as f32 - 0.5;
        let visit = |row: usize, values: &mut [T]| {
            let (sin, cos) = self::latitude(height, row).sin_cos();
            let part = (reach.cos() - sin * center.z) / (cos * latitude.cos()).max(1e-6);
            if part >= 1.0 {
                return;
            }
            let half = if part <= -1.0 { width as f32 / 2.0 } else { part.acos() / TAU * width as f32 };
            let from = (middle - half).ceil() as i64;
            let count = ((2.0 * half) as i64 + 1).min(width as i64);
            for column in from..from + count {
                let column = column.rem_euclid(width as i64) as usize;
                work(direction((sin, cos), self.turns[column]), &mut values[column]);
            }
        };
        let rows = self.values.chunks_mut(width).enumerate().skip(first).take(last - first + 1);
        // Handing out a small piece of work costs more than doing it.
        if last - first < 48 {
            rows.for_each(|(row, values)| visit(row, values));
        } else {
            let mut rows: Vec<(usize, &mut [T])> = rows.collect();
            workers.for_each(&mut rows, |(row, values)| visit(*row, values));
        }
    }

    pub(crate) fn nearest(&self, p: Vec3) -> T {
        let row = (0.5 - p.z.clamp(-1.0, 1.0).asin() / PI) * self.height as f32;
        let column = (p.y.atan2(p.x) / TAU + 0.5) * self.width() as f32;
        let row = (row as usize).min(self.height - 1);
        self.values[row * self.width() + column as usize % self.width()]
    }
}

fn latitude(height: usize, row: usize) -> f32 {
    (0.5 - (row as f32 + 0.5) / height as f32) * PI
}

/// Where a place lies on the unit sphere, by sine and cosine of its latitude and longitude: x toward longitude 0, z north.
fn direction((up, across): (f32, f32), (sin, cos): (f32, f32)) -> Vec3 {
    Vec3::new(across * cos, across * sin, up)
}

/// The angle between two directions, exact for tiny ones, too.
pub(crate) fn angle(a: Vec3, b: Vec3) -> f32 {
    2.0 * (a.distance(b) / 2.0).min(1.0).asin()
}
