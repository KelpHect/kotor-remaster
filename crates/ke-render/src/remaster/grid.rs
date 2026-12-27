use ke_gpu::{Device, ViewIndex, shader_data};
use ke_graph::{BufferId, Frame, Pass};
use ke_math::{Vec3, Vec4};

use super::AreaLight;
use super::area_light::brightness;
use super::rooms::{Rooms, Sample};
use crate::RenderError;
use crate::rows::{Copies, Table, rows};

/// The light in the rooms of an area, for everything that has no lightmap of its own: people, doors, the crowns of trees.
///
/// A lightmap says how much light falls on a surface. What stands near it and faces the same way gets about as much, with
/// the shadows of walls and roofs. So every cell of the grid holds the light for six directions, each mixed from the
/// surfaces near by that face it.
#[derive(Debug)]
pub(super) struct LightGrid {
    low: Vec3,
    /// The side of a cell in metres.
    side: f32,
    size: [u32; 3],
    cells: Vec<CellRow>,
}

rows! {
    /// `GridCell` in `grid.hlsli`.
    struct CellRow {
        /// The light on surfaces that face X, Y and Z, and on those that face the other way: the square roots of red, green
        /// and blue with 10 bits each.
        ahead: [u32; 3],
        behind: [u32; 3],
        /// How much of the sun reaches the place, from 0 to 1.
        sun: f32,
        /// How well all that is known, from nearly 0 to 1.
        known: f32,
    }
}

shader_data! {
    /// `GridPlaces` in `grid.hlsli`.
    pub(crate) struct GridConstants {
        low: Vec3,
        side: f32,
        size: [u32; 3],
        cells: ViewIndex,
    }
}

/// What is mixed for a cell: the sum in the first three numbers and the weights in the last, for each of [`SIDES`] and for
/// the share of the sun.
type Mix = [Vec4; 7];

const SIDES: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];
const SUN: usize = 6;

/// About so many cells are the most. Where that isn't enough for cells of a metre, they are larger.
const MOST_CELLS: f32 = 200_000.0;
/// With less than that, a cell knows nothing.
const LEAST: f32 = 1e-3;

impl LightGrid {
    /// Works the grid out. `None` for an area without lightmaps.
    pub(super) fn new(rooms: &Rooms, light: &AreaLight) -> Option<Self> {
        let [low, high] = rooms.bounds()?;
        let whole = high - low + Vec3::splat(3.0);
        let side = (whole.x * whole.y * whole.z / MOST_CELLS).cbrt().max(1.0);
        Some(Self::from_samples(&rooms.samples(2.0 / (side * side)), [low, high], side, light))
    }

    fn from_samples(samples: &[Sample], [low, high]: [Vec3; 2], side: f32, light: &AreaLight) -> Self {
        let low = low - Vec3::splat(side);
        let size = (high - low).to_array().map(|length| (length / side).ceil() as usize + 2);
        let mut mixes = vec![Mix::default(); size.iter().product()];
        for sample in samples {
            add(&mut mixes, size, (sample.place - low) * (1.0 / side), sample, light);
        }
        let known = spread(&mut mixes, size);
        let mean = mean(samples);
        let cells = mixes.iter().zip(known).map(|(mix, known)| cell(mix, known, mean)).collect();
        Self { low, side, size: size.map(|count| count as u32), cells }
    }
}

/// Mixes the light on a point into the cells before it. `at` is its place, counted in cells.
fn add(mixes: &mut [Mix], size: [usize; 3], at: Vec3, sample: &Sample, light: &AreaLight) {
    /// How many cells away a point still counts.
    const REACH: f32 = 2.5;
    let mut rest = sample.light;
    let mut parts: Mix = Mix::default();
    if let Some(sun) = &light.sun {
        let facing = sample.normal.dot(sun.way()).max(0.0);
        let full = sun.light * facing;
        // Surfaces that the sun only grazes say little about shadows.
        if facing > 0.1 && brightness(full) > 0.0 {
            let beyond_sky = sample.light - light.sky * (0.5 + 0.5 * sample.normal.z);
            let share = (brightness(beyond_sky) / brightness(full)).clamp(0.0, 1.0);
            rest = (rest - full * share).max(Vec3::ZERO);
            parts[SUN] = Vec4::new(share, 0.0, 0.0, 1.0) * facing;
        }
    }
    for (part, side) in parts.iter_mut().zip(SIDES) {
        *part = rest.extend(1.0) * sample.normal.dot(side).max(0.0).powi(2);
    }
    let [from, to] = [-REACH, REACH].map(|reach| (at + Vec3::splat(reach - 0.5)).to_array().map(f32::ceil));
    let range = |axis: usize| from[axis].max(0.0) as usize..(to[axis].max(0.0) as usize).min(size[axis]);
    for z in range(2) {
        for y in range(1) {
            for x in range(0) {
                let way = Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5) - at;
                let before = way.dot(sample.normal);
                // Behind the surface is another room.
                if before < -0.75 {
                    continue;
                }
                let beside = (way - sample.normal * before).length_squared();
                let weight = sample.weight * (-beside - (before.max(0.0) * 0.5).powi(2)).exp();
                let mix = &mut mixes[(z * size[1] + y) * size[0] + x];
                mix.iter_mut().zip(parts).for_each(|(mix, part)| *mix += part * weight);
            }
        }
    }
}

/// Gives what no surface near by says the light of the neighbours, step by step. Returns how well each cell is known.
fn spread(mixes: &mut [Mix], size: [usize; 3]) -> Vec<f32> {
    /// How many cells far the light of a surface goes into empty space.
    const STEPS: usize = 8;
    let knows = |mix: &Mix| mix[..SUN].iter().any(|side| side.w > LEAST);
    let mut known: Vec<f32> = mixes.iter().map(|mix| if knows(mix) { 1.0 } else { 0.0 }).collect();
    let strides = [1, size[0], size[0] * size[1]];
    for _ in 0..STEPS {
        let mut found = Vec::new();
        for (index, mix) in mixes.iter().enumerate() {
            if mix.iter().all(|part| part.w > LEAST) {
                continue;
            }
            let place = [index % size[0], index / size[0] % size[1], index / strides[2]];
            let beside = (0..3).flat_map(|axis| {
                let before = (place[axis] > 0).then(|| index - strides[axis]);
                let after = (place[axis] + 1 < size[axis]).then(|| index + strides[axis]);
                [before, after].into_iter().flatten()
            });
            let beside: Vec<&Mix> = beside.map(|index| &mixes[index]).collect();
            for part in (0..mix.len()).filter(|part| mix[*part].w <= LEAST) {
                let others = beside.iter().map(|other| other[part]).filter(|other| other.w > LEAST);
                let sum = others.map(|other| other * (1.0 / other.w)).fold(Vec4::ZERO, |sum, other| sum + other);
                if sum.w > 0.0 {
                    // Just enough to count as known in the next step.
                    found.push((index, part, sum * (2.0 * LEAST / sum.w)));
                }
            }
        }
        for (index, part, light) in found {
            mixes[index][part] = light;
            known[index] = known[index].max(0.2);
        }
    }
    known
}

fn cell(mix: &Mix, known: f32, mean: Vec3) -> CellRow {
    let mixed =
        |part: usize| Some(mix[part]).filter(|part| part.w > LEAST).map(|part| part.truncate() * (1.0 / part.w));
    // A side that nothing faces, such as the one to the ground in the open, gets only what the ground gives back.
    let (sum, count) =
        (0..SUN).filter_map(mixed).fold((Vec3::ZERO, 0.0), |(sum, count), side| (sum + side, count + 1.0));
    let other = if count > 0.0 { sum * (0.25 / count) } else { mean };
    let side = |part: usize| pack(mixed(part).unwrap_or(other));
    CellRow {
        ahead: [0, 1, 2].map(side),
        behind: [3, 4, 5].map(side),
        sun: mixed(SUN).map_or(1.0, |share| share.x),
        known: known.max(1e-3),
    }
}

/// `unpack_light` in `grid.hlsli` is the way back.
fn pack(light: Vec3) -> u32 {
    let [red, green, blue] = light.to_array().map(|part| (part.clamp(0.0, 1.0).sqrt() * 1023.0).round() as u32);
    red | green << 10 | blue << 20
}

fn mean(samples: &[Sample]) -> Vec3 {
    let weight: f32 = samples.iter().map(|sample| sample.weight).sum();
    samples.iter().map(|sample| sample.light * sample.weight).sum::<Vec3>() * (1.0 / weight.max(1e-6))
}

/// The grid of the area that the player is in, on the graphics card.
#[derive(Debug)]
pub(super) struct GridTable {
    cells: Table<CellRow>,
    places: GridConstants,
}

/// The grid in a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid<'f> {
    cells: BufferId<'f>,
    places: GridConstants,
}

impl GridTable {
    pub(super) fn new() -> Self {
        Self { cells: Table::new("light grid"), places: GridConstants::none() }
    }

    /// Takes another grid, or none.
    pub(super) fn set(&mut self, grid: Option<LightGrid>) {
        *self = Self::new();
        if let Some(LightGrid { low, side, size, cells }) = grid {
            self.cells.take(cells.into_iter());
            self.places = GridConstants { low, side, size, cells: ViewIndex::NONE };
        }
    }

    pub(super) fn send<'f>(
        &mut self,
        device: &Device,
        frame: &mut Frame<'f>,
        copies: &mut Copies<'f>,
    ) -> Result<Grid<'f>, RenderError> {
        Ok(Grid { cells: self.cells.send(device, frame, copies)?, places: self.places })
    }
}

impl GridConstants {
    fn none() -> Self {
        Self { low: Vec3::ZERO, side: 1.0, size: [0; 3], cells: ViewIndex::NONE }
    }
}

impl<'f> Grid<'f> {
    /// Lets the shaders of a pass use the grid.
    pub(super) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> GridConstants {
        GridConstants { cells: pass.read(self.cells), ..self.places }
    }
}

#[cfg(test)]
mod tests {
    use super::super::area_light::Sun;
    use super::*;

    /// Points on a square of 12 by 12 metres around the origin, with the light that a function says.
    fn square(normal: Vec3, across: Vec3, light: impl Fn(Vec3) -> Vec3) -> Vec<Sample> {
        let along = normal.cross(across);
        let steps = (0..24).flat_map(|x| (0..24).map(move |y| (x as f32 * 0.5 - 5.75, y as f32 * 0.5 - 5.75)));
        let place = |(x, y)| across * x + along * y;
        steps.map(place).map(|place| Sample { place, normal, light: light(place), weight: 0.25 }).collect()
    }

    /// The light for a direction in the cell around a place.
    fn light_at(grid: &LightGrid, place: Vec3, side: usize) -> (Vec3, f32) {
        let [x, y, z] = ((place - grid.low) * (1.0 / grid.side)).to_array().map(|part| part as usize);
        let cell = grid.cells[(z * grid.size[1] as usize + y) * grid.size[0] as usize + x];
        let bits = if side < 3 { cell.ahead[side] } else { cell.behind[side - 3] };
        let part = |shift: u32| ((bits >> shift & 1023) as f32 / 1023.0).powi(2);
        (Vec3::new(part(0), part(10), part(20)), cell.sun)
    }

    fn assert_near(light: Vec3, expected: Vec3, what: &str) {
        assert!((light - expected).abs().max_element() < 0.03, "{what}: {light:?} instead of {expected:?}");
    }

    const CORNERS: [Vec3; 2] = [Vec3::new(-6.0, -6.0, 0.0), Vec3::new(6.0, 6.0, 5.0)];

    #[test]
    fn who_stands_before_a_surface_gets_its_light() {
        let (dim, red) = (Vec3::splat(0.2), Vec3::new(0.6, 0.1, 0.1));
        let floor = square(Vec3::Z, Vec3::X, |place| if place.x < 0.0 { Vec3::ZERO } else { dim });
        let wall = square(Vec3::X, Vec3::Y, |_| red);
        let wall = wall.into_iter().map(|sample| Sample { place: sample.place - Vec3::X * 6.0, ..sample });
        let samples: Vec<Sample> = floor.into_iter().chain(wall).collect();
        let grid = LightGrid::from_samples(&samples, CORNERS, 1.0, &AreaLight::default());
        assert_near(light_at(&grid, Vec3::new(4.5, 0.0, 0.5), 2).0, dim, "from above on the bright half");
        assert_near(light_at(&grid, Vec3::new(-3.5, 0.0, 0.5), 2).0, Vec3::ZERO, "from above on the dark half");
        assert_near(light_at(&grid, Vec3::new(-5.5, 0.0, 1.5), 0).0, red, "what faces away from the red wall");
        assert_near(light_at(&grid, Vec3::new(4.5, 0.0, 4.5), 2).0, dim, "high above the floor");
        assert!(light_at(&grid, Vec3::new(-6.5, 0.0, 2.5), 0).0.x > 0.0, "behind the wall somebody knows the room");
    }

    #[test]
    fn the_sun_is_taken_out_of_the_light_and_its_shadow_stays() {
        let sun = Sun { direction: 90.0, height: 60.0, light: Vec3::new(0.8, 0.7, 0.5) };
        let light = AreaLight { sun: Some(sun), sky: Vec3::new(0.05, 0.1, 0.2) };
        let in_shadow = |place: Vec3| place.x < 0.0;
        let full = light.sky + sun.light * sun.way().z;
        let floor = square(Vec3::Z, Vec3::X, |place| if in_shadow(place) { light.sky } else { full });
        let grid = LightGrid::from_samples(&floor, CORNERS, 1.0, &light);
        for (x, share) in [(-4.5, 0.0), (4.5, 1.0)] {
            let (rest, found) = light_at(&grid, Vec3::new(x, 0.0, 0.5), 2);
            assert_near(rest, light.sky, "the sky is the same in and out of the shadow");
            assert!((found - share).abs() < 0.02, "{found} of the sun at {x}");
        }
    }

    #[test]
    fn a_grid_without_samples_is_dark() {
        let grid = LightGrid::from_samples(&[], CORNERS, 1.0, &AreaLight::default());
        assert_eq!(light_at(&grid, Vec3::ZERO, 2).0, Vec3::ZERO);
    }
}
