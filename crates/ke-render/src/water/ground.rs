use ke_math::{Vec2, Vec3};

use super::scenery::{Part, Scenery};
use super::survey::{height_at, normal_and_area};
use super::{AreaWater, Body, Kind, MeshName};

/// What lies under a body of water and around it, seen from above: a height picture of the ground with what follows from it.
///
/// It is a grid of cells whose rows run along X. It is made once, when the area is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// The corner with the smallest coordinates.
    pub origin: Vec2,
    /// The side of a cell in metres.
    pub cell: f32,
    /// Cells along X and along Y.
    pub size: [usize; 2],
    /// The cells, row by row.
    pub cells: Vec<Cell>,
}

/// A place in a [`Ground`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// How high the water stands at rest. Beside a stream it is the level of the nearest water.
    pub level: f32,
    /// How deep the water is at rest, in metres. On land it is less than zero: how far the land rises above the level.
    pub depth: f32,
    /// How far it is to the nearest shore, in metres. Less than zero on land.
    pub shore: f32,
    /// How far it is to the edge of the meshes that the original shows the water with. Less than zero beside them.
    pub edge: f32,
    /// How the water moves, in metres per second.
    pub flow: Vec2,
    /// How much water falls into it here: 0 none, 1 what a waterfall brings.
    pub stir: f32,
    /// 1 where the area has ground. Towards its edge it fades, and where it is 0 the depth is a guess, and nobody has modelled
    /// what one sees down there.
    pub modelled: f32,
}

impl Ground {
    /// Looks from above at a body of an area, which is one of `water.bodies`.
    pub fn new(scenery: &Scenery, water: &AreaWater, body: &Body) -> Self {
        let is_in =
            |names: &[MeshName], part: &Part| names.iter().any(|name| name.is(part.name.model, &part.name.node));
        let own: Vec<&Part> = scenery.parts.iter().filter(|part| is_in(&body.meshes, part)).collect();
        // A mesh that shows basins at several heights has a body for each, and every triangle is of the one it is nearest to.
        let is_nearest = |part: &Part, triangle: &[Vec3; 3]| {
            let height = triangle.iter().map(|corner| corner.z).sum::<f32>() / 3.0;
            let away = |body: &Body| (body.level - height).abs();
            let others = water.bodies.iter().filter(|other| is_in(&other.meshes, part));
            others.map(away).all(|other| away(body) <= other)
        };
        let shown: Vec<&[Vec3; 3]> =
            own.iter().flat_map(|part| part.triangles.iter().filter(|triangle| is_nearest(part, triangle))).collect();
        let is_solid = |part: &&Part| part.is_solid() && part.bump_is_still() && !is_in(&water.painted, part);
        let solid: Vec<&[Vec3; 3]> = scenery.parts.iter().filter(is_solid).flat_map(|part| &part.triangles).collect();
        let grid = Grid::over(&extent(&shown, &solid, body), if body.kind == Kind::Sea { 0.25 } else { 0.1 });

        let follows_meshes = matches!(body.kind, Kind::Stream { .. } | Kind::Puddle);
        let mut levels = grid.values(f32::NAN);
        if body.kind == Kind::Sea {
            levels.fill(body.level);
        } else {
            for triangle in &shown {
                grid.cover(triangle, |cell, z| {
                    levels[cell] = levels[cell].max(if follows_meshes { z } else { body.level })
                });
            }
        }
        let has_water: Vec<bool> = levels.iter().map(|level| !level.is_nan()).collect();
        let levels: Vec<f32> =
            grid.nearest(&has_water).iter().map(|near| near.map_or(body.level, |(cell, _)| levels[cell])).collect();

        let heights = heights(&grid, &solid, &levels, body);
        // Where people walk on dry feet below the level there is a room that the water doesn't reach. In the water that the
        // original shows they wade.
        let shows_water = |cell: usize| body.kind != Kind::Sea && has_water[cell];
        let mut is_dry = vec![false; heights.len()];
        for face in scenery.ground.iter().filter(|face| DRY.contains(&face.surface)) {
            grid.cover(&face.corners, |cell, z| is_dry[cell] |= z < levels[cell] - 0.2 && !shows_water(cell));
        }

        let depths = depths(&grid, body, &levels, &heights, &has_water, &is_dry);
        let is_water: Vec<bool> = depths.iter().map(|depth| *depth > 0.0).collect();
        // Waves follow the shore, but not into every corner.
        let shores = grid.smooth(&distances(&grid, &is_water), if body.kind == Kind::Sea { 1.5 } else { 0.0 });
        let flows = match body.kind {
            Kind::Stream { speed } => flows(&grid, &own, &depths, &heights, speed),
            _ => vec![Vec2::ZERO; depths.len()],
        };
        let edges = distances(&grid, &has_water);
        let is_modelled: Vec<bool> = heights.iter().map(|height| !height.is_nan()).collect();
        let inland = distances(&grid, &is_modelled);
        let stirs = stirs(&grid, scenery, water, &levels);
        let cells = (0..depths.len()).map(|cell| Cell {
            level: levels[cell],
            depth: depths[cell],
            shore: shores[cell],
            edge: edges[cell],
            flow: flows[cell],
            stir: stirs[cell],
            modelled: (inland[cell] / FADES).clamp(0.0, 1.0),
        });
        Self { origin: grid.origin, cell: grid.cell, size: grid.size, cells: cells.collect() }
    }

    /// The cell at a place, or the nearest one at the edge.
    pub fn at(&self, place: Vec2) -> &Cell {
        let grid = Grid { origin: self.origin, cell: self.cell, size: self.size };
        &self.cells[grid.cell_at(place)]
    }

    /// The corner with the largest coordinates.
    pub fn end(&self) -> Vec2 {
        self.origin + Vec2::new(self.size[0] as f32, self.size[1] as f32) * self.cell
    }
}

/// Ground up to this far above the water counts as its shore. What is higher is a bridge or a ceiling.
const HEADROOM: f32 = 1.5;

/// Ground that lies further below a lake or stream has nothing to do with it.
pub(super) const DEEPEST: f32 = 30.0;

/// The rows of `surfacemat.2da` on which people walk with dry feet: from `Dirt` over `Metal` to `Door`, but not `Water`,
/// `Puddles` and `Swamp`. Ground that nobody walks on can lie in a basin.
const DRY: [u32; 9] = [1, 3, 4, 5, 9, 10, 13, 14, 18];

/// The most cells along a side.
const MOST: f32 = 1024.0;

/// The box on the map that the picture has to show.
fn extent(water: &[&[Vec3; 3]], solid: &[&[Vec3; 3]], body: &Body) -> [Vec2; 2] {
    let nothing = [Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)];
    let around = |[low, high]: [Vec2; 2], corner: Vec3| [low.min(corner.truncate()), high.max(corner.truncate())];
    let (corners, margin) = if body.kind == Kind::Sea {
        // The land that the sea washes around. Everything else is open water.
        let washed = |triangle: &&&[Vec3; 3]| {
            let (low, high) =
                triangle.iter().fold((f32::MAX, f32::MIN), |(l, h), corner| (l.min(corner.z), h.max(corner.z)));
            low < body.level + HEADROOM && high > body.level - body.depth && normal_and_area(triangle).1 < 10_000.0
        };
        let washed = solid.iter().filter(washed).copied().flatten();
        (washed.copied().fold(nothing, around), 30.0)
    } else {
        (water.iter().copied().flatten().copied().fold(nothing, around), 1.0)
    };
    if corners[0].x > corners[1].x {
        [Vec2::ZERO; 2]
    } else {
        [corners[0] - Vec2::splat(margin), corners[1] + Vec2::splat(margin)]
    }
}

/// How high the ground is in every cell, or not a number where there is none.
fn heights(grid: &Grid, solid: &[&[Vec3; 3]], levels: &[f32], body: &Body) -> Vec<f32> {
    // The highest ground under water, the lowest that rises out of it, and the lowest underside of something above it.
    let (mut bed, mut top, mut under) = (grid.values(f32::MIN), grid.values(f32::MAX), grid.values(f32::MAX));
    let deepest = if body.kind == Kind::Sea { body.depth } else { DEEPEST };
    for triangle in solid {
        let faces_up = normal_and_area(triangle).0.z;
        if faces_up.abs() < 0.1 {
            continue;
        }
        grid.cover(triangle, |cell, z| {
            let above = z - levels[cell];
            if above > HEADROOM || above < -deepest {
            } else if faces_up < 0.0 {
                if above > 0.0 {
                    under[cell] = under[cell].min(z);
                }
            } else if above > 0.0 {
                top[cell] = top[cell].min(z);
            } else {
                bed[cell] = bed[cell].max(z);
            }
        });
    }
    let height = |cell: usize| {
        // Under a bridge the first thing above the water is its underside. A rock shows its top.
        let rises = top[cell] < f32::MAX && top[cell] < under[cell];
        if rises {
            top[cell]
        } else if bed[cell] > f32::MIN {
            bed[cell]
        } else {
            f32::NAN
        }
    };
    (0..bed.len()).map(height).collect()
}

/// The depth everywhere, also where the area has no ground.
fn depths(grid: &Grid, body: &Body, levels: &[f32], heights: &[f32], has_water: &[bool], is_dry: &[bool]) -> Vec<f32> {
    let known: Vec<f32> = levels.iter().zip(heights).map(|(level, height)| level - height).collect();
    let depth = |cell: usize, unknown: f32| {
        if is_dry[cell] {
            -HEADROOM
        } else if !known[cell].is_nan() {
            known[cell]
        } else {
            // Beside the water's own meshes there is water only where the ground lies below its level.
            if has_water[cell] { unknown } else { -HEADROOM }
        }
    };
    if body.kind != Kind::Sea {
        // The bed goes on as it was last seen and falls to the full depth. A bank says nothing about it.
        let is_bed: Vec<bool> = known.iter().zip(has_water).map(|(depth, water)| *water && *depth > 0.0).collect();
        let nearest = grid.nearest(&is_bed);
        let guess =
            |cell: usize| nearest[cell].map_or(body.depth, |(bed, distance)| goes_on(known[bed], body.depth, distance));
        return (0..known.len()).map(|cell| depth(cell, guess(cell))).collect();
    }
    // The ground goes on as it was last seen, and further out falls away from the shore until the water has its full depth.
    let start: Vec<f32> = known.iter().map(|depth| if depth.is_nan() { f32::NAN } else { depth.max(0.0) }).collect();
    let falling = grid.lowest_cones(&start, body.shore.slope);
    let is_known: Vec<bool> = known.iter().map(|depth| !depth.is_nan()).collect();
    let nearest = grid.nearest(&is_known);
    let guess = |cell: usize| {
        let far = body.depth * (1.0 - (-falling[cell] / body.depth).exp());
        let Some((ground, distance)) = nearest[cell] else { return body.depth };
        goes_on(start[ground], far, distance)
    };
    let guesses: Vec<f32> = (0..known.len()).map(guess).collect();
    let guesses = grid.smooth(&guesses, 1.0);
    (0..known.len()).map(|cell| depth(cell, guesses[cell])).collect()
}

/// The depth so many metres beyond the last ground that is modelled, between the depth there and the one far out.
fn goes_on(last: f32, far: f32, distance: f32) -> f32 {
    let share = (distance / GOES_ON).min(1.0);
    last + (far - last) * share * share * (3.0 - 2.0 * share)
}

/// Over how many metres before its edge the ground of the area gives way to the guess.
const FADES: f32 = 1.6;

/// How far out the last ground that is modelled still says how deep the water is, in metres.
const GOES_ON: f32 = 5.0;

/// How strongly the falls of the area stir the water. It gets still over about a metre.
fn stirs(grid: &Grid, scenery: &Scenery, water: &AreaWater, levels: &[f32]) -> Vec<f32> {
    let mut stirs = grid.values(0.0_f32);
    for fall in &water.falls {
        let mut lands = vec![false; levels.len()];
        for name in super::falls::meshes_of(water, fall) {
            for part in scenery.parts.iter().filter(|part| name.is(part.name.model, &part.name.node)) {
                for [a, b, c] in &part.triangles {
                    // The lowest edge of a sheet reaches the water, or ends a little above or below it.
                    for (from, to) in [(a, b), (b, c), (c, a)] {
                        let steps = (from.distance(*to) / grid.cell).ceil().max(1.0) as usize;
                        for step in 0..=steps {
                            let place = from.lerp(*to, step as f32 / steps as f32);
                            let cell = grid.cell_at(place.truncate());
                            let is_near = grid.middle(cell).distance(place.truncate()) < grid.cell;
                            lands[cell] |= is_near && (place.z - levels[cell]).abs() < 0.6;
                        }
                    }
                }
            }
        }
        for (stir, near) in stirs.iter_mut().zip(grid.nearest(&lands)) {
            let here = near.map_or(0.0, |(_, distance)| fall.density * (-distance / 0.55).exp());
            *stir = stir.max(here);
        }
    }
    stirs
}

/// How far it is to the border of the cells that are set. Less than zero outside of them.
fn distances(grid: &Grid, set: &[bool]) -> Vec<f32> {
    let others: Vec<bool> = set.iter().map(|set| !set).collect();
    let (to_others, to_set) = (grid.nearest(&others), grid.nearest(set));
    let far = MOST * grid.cell;
    // The line runs between the middles of the cells.
    let distance = |near: Option<(usize, f32)>| near.map_or(far, |(_, distance)| distance - grid.cell * 0.5);
    let cells = to_others.into_iter().zip(to_set).zip(set);
    cells.map(|((others, own), is_set)| if *is_set { distance(others) } else { -distance(own) }).collect()
}

/// How a stream runs through its bed.
///
/// The texture of the original moves along the stream, so it says which way is down. The water between the banks then flows
/// like a potential: into every cell as much as out of it, around rocks and faster where it is narrow or shallow.
fn flows(fine: &Grid, water: &[&Part], depths: &[f32], heights: &[f32], speed: f32) -> Vec<Vec2> {
    // Rocks and banks are larger than this, and the time to work it out grows with the third power.
    let grid = fine.with_cells_of(0.5);
    let mut way = grid.values(f32::NAN);
    for part in water {
        for (triangle, coordinates) in part.triangles.iter().zip(&part.coordinates) {
            let along = coordinates.map(|place| -(place.x * part.scroll.x + place.y * part.scroll.y));
            let flat = [0, 1, 2].map(|corner| triangle[corner].truncate().extend(along[corner]));
            grid.cover(&flat, |cell, along| way[cell] = along);
        }
    }
    let depth: Vec<f32> = (0..way.len())
        .map(|cell| {
            let there = fine.cell_at(grid.middle(cell));
            if heights[there].is_nan() || way[cell].is_nan() { 0.0 } else { depths[there] }
        })
        .collect();
    let ways = way.iter().zip(&depth).filter(|(_, depth)| **depth > 0.0).map(|(way, _)| *way);
    let (low, high) = ways.fold((f32::MAX, f32::MIN), |(low, high), way| (low.min(way), high.max(way)));
    if high <= low {
        return fine.values(Vec2::ZERO);
    }

    // The potential falls from 1 at the source to 0 at the mouth.
    let mut potential: Vec<f32> = way.iter().map(|way| (high - way) / (high - low)).collect();
    let is_end = |cell: usize| !(0.01..=0.99).contains(&potential[cell]);
    let ends: Vec<bool> = (0..potential.len()).map(is_end).collect();
    let [columns, rows] = grid.size;
    let neighbours = |cell: usize| {
        let (x, y) = (cell % columns, cell / columns);
        let near = [
            (x > 0).then(|| cell - 1),
            (x + 1 < columns).then_some(cell + 1),
            (y > 0).then(|| cell - columns),
            (y + 1 < rows).then_some(cell + columns),
        ];
        near.map(|near| near.filter(|near| depth[*near] > 0.0))
    };
    for round in 0..2 * rows.max(columns) {
        for y in 0..rows {
            for cell in (y * columns + (y + round) % 2..(y + 1) * columns).step_by(2) {
                if depth[cell] <= 0.0 || ends[cell] {
                    continue;
                }
                let (mut sum, mut weight) = (0.0, 0.0);
                for near in neighbours(cell).into_iter().flatten() {
                    let conductance = (depth[cell] + depth[near]).clamp(0.1, 4.0);
                    sum += potential[near] * conductance;
                    weight += conductance;
                }
                if weight > 0.0 {
                    potential[cell] += 1.7 * (sum / weight - potential[cell]);
                }
            }
        }
    }
    let slope = |cell: usize| {
        let [left, right, down, up] = neighbours(cell).map(|near| near.map(|near| potential[near]));
        // Nothing flows through a bank.
        let step =
            |before: Option<f32>, after: Option<f32>| before.zip(after).map_or(0.0, |(before, after)| before - after);
        if depth[cell] > 0.0 { Vec2::new(step(left, right), step(down, up)) } else { Vec2::ZERO }
    };
    let flows: Vec<Vec2> = (0..potential.len()).map(slope).collect();
    let speeds: Vec<f32> = flows.iter().map(|flow| flow.length()).filter(|speed| *speed > 0.0).collect();
    let mean = speeds.iter().sum::<f32>() / speeds.len().max(1) as f32;
    let scale = if mean > 0.0 { speed / mean } else { 0.0 };
    // In a gap between two rocks the potential knows no limit.
    let fastest = 3.0 * speed;
    let limited = |flow: Vec2| flow * (fastest / flow.length().max(fastest));
    let flows: Vec<Vec2> = flows.into_iter().map(|flow| limited(flow * scale)).collect();
    (0..fine.size[0] * fine.size[1]).map(|cell| grid.blend(&flows, fine.middle(cell))).collect()
}

/// The cells of a picture without their content.
struct Grid {
    origin: Vec2,
    cell: f32,
    size: [usize; 2],
}

impl Grid {
    /// Cells of at least `finest` metres over a box on the map.
    fn over([low, high]: &[Vec2; 2], finest: f32) -> Self {
        let extent = *high - *low;
        let cell = (extent.max_element() / MOST).max(finest);
        let cells = |length: f32| ((length / cell).ceil() as usize).max(1);
        Self { origin: *low, cell, size: [cells(extent.x), cells(extent.y)] }
    }

    /// The same box with other cells.
    fn with_cells_of(&self, cell: f32) -> Self {
        let size = self.size.map(|cells| ((cells as f32 * self.cell / cell).ceil() as usize).max(1));
        Self { origin: self.origin, cell, size }
    }

    /// The place in the middle of a cell.
    fn middle(&self, cell: usize) -> Vec2 {
        let place = Vec2::new((cell % self.size[0]) as f32, (cell / self.size[0]) as f32);
        self.origin + (place + Vec2::splat(0.5)) * self.cell
    }

    /// The cell at a place, or the nearest one at the edge.
    fn cell_at(&self, place: Vec2) -> usize {
        let along = |axis: usize| {
            let cell = ((place[axis] - self.origin[axis]) / self.cell).floor();
            cell.clamp(0.0, (self.size[axis] - 1) as f32) as usize
        };
        along(1) * self.size[0] + along(0)
    }

    /// The values around a place, blended.
    fn blend(&self, values: &[Vec2], place: Vec2) -> Vec2 {
        let step = Vec2::splat(self.cell * 0.5);
        let corner = place - step;
        let share = (corner - self.middle(self.cell_at(corner))) / self.cell;
        let share = share.clamp(Vec2::ZERO, Vec2::ONE);
        let at = |x: f32, y: f32| values[self.cell_at(corner + Vec2::new(x, y) * self.cell)];
        at(0.0, 0.0).lerp(at(1.0, 0.0), share.x).lerp(at(0.0, 1.0).lerp(at(1.0, 1.0), share.x), share.y)
    }

    fn values<T: Clone>(&self, value: T) -> Vec<T> {
        vec![value; self.size[0] * self.size[1]]
    }

    /// Hands out every cell whose middle lies under a triangle, with the triangle's height there.
    fn cover(&self, triangle: &[Vec3; 3], mut visit: impl FnMut(usize, f32)) {
        let corners = triangle.map(|corner| (corner.truncate() - self.origin) / self.cell - Vec2::splat(0.5));
        let low = corners[0].min(corners[1]).min(corners[2]);
        let high = corners[0].max(corners[1]).max(corners[2]);
        let range = |axis: usize| {
            let last = self.size[axis] as f32 - 1.0;
            (low[axis].ceil().max(0.0) as usize, high[axis].floor().min(last))
        };
        let ((left, right), (bottom, top)) = (range(0), range(1));
        if right < 0.0 || top < 0.0 {
            return;
        }
        for y in bottom..=top as usize {
            for x in left..=right as usize {
                let cell = y * self.size[0] + x;
                if let Some(z) = height_at(triangle, self.middle(cell)) {
                    visit(cell, z);
                }
            }
        }
    }

    /// The mean of the values up to `radius` metres away along each axis.
    fn smooth(&self, values: &[f32], radius: f32) -> Vec<f32> {
        let [columns, rows] = self.size;
        let reach = (radius / self.cell).round() as usize;
        let mean = |count: usize, value: &dyn Fn(usize) -> f32, place: usize| {
            let range = place.saturating_sub(reach)..(place + reach + 1).min(count);
            let length = range.len() as f32;
            range.map(value).sum::<f32>() / length
        };
        let cells = 0..columns * rows;
        let across: Vec<f32> = cells
            .clone()
            .map(|cell| mean(columns, &|x| values[cell / columns * columns + x], cell % columns))
            .collect();
        cells.map(|cell| mean(rows, &|y| across[y * columns + cell % columns], cell / columns)).collect()
    }

    /// The lowest of the cones that stand on their tips on all cells with a value: each rises by `slope` per metre. Values
    /// that aren't numbers have no cone.
    fn lowest_cones(&self, values: &[f32], slope: f32) -> Vec<f32> {
        let [columns, rows] = self.size.map(usize::cast_signed);
        let mut lowest: Vec<f32> = values.iter().map(|value| if value.is_nan() { f32::MAX } else { *value }).collect();
        // One pass from the lower left with the neighbours that come before, one back with the others.
        for turn in [1, -1] {
            for step in 0..rows * columns {
                let cell = if turn == 1 { step } else { rows * columns - 1 - step };
                let (x, y) = (cell % columns, cell / columns);
                for (dx, dy) in [(-1, 0), (-1, -1), (0, -1), (1, -1)] {
                    let (near_x, near_y) = (x + dx * turn, y + dy * turn);
                    if (0..columns).contains(&near_x) && (0..rows).contains(&near_y) {
                        let way = if dx != 0 && dy != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
                        let near = lowest[(near_y * columns + near_x).cast_unsigned()] + way * self.cell * slope;
                        let here = &mut lowest[cell.cast_unsigned()];
                        *here = here.min(near);
                    }
                }
            }
        }
        lowest
    }

    /// For every cell the nearest one that is set, and how far away it is in metres. `None` when none is set.
    ///
    /// Two passes, each along one axis (Felzenszwalb and Huttenlocher, 2012).
    fn nearest(&self, set: &[bool]) -> Vec<Option<(usize, f32)>> {
        let [columns, rows] = self.size;
        // Along each column: the row of the nearest one.
        let mut in_column: Vec<Option<usize>> = vec![None; set.len()];
        for x in 0..columns {
            let mut last = None;
            for y in 0..rows {
                last = if set[y * columns + x] { Some(y) } else { last };
                in_column[y * columns + x] = last;
            }
            last = None;
            for y in (0..rows).rev() {
                last = if set[y * columns + x] { Some(y) } else { last };
                let above = in_column[y * columns + x];
                in_column[y * columns + x] = match (above, last) {
                    (Some(above), Some(below)) if below - y < y - above => Some(below),
                    (None, below) => below,
                    (above, _) => above,
                };
            }
        }
        // Along each row: the lowest of the parabolas that stand on its cells.
        let mut result = vec![None; set.len()];
        let mut hull: Vec<(usize, f32)> = Vec::new();
        for y in 0..rows {
            let height = |x: usize| in_column[y * columns + x].map(|row| (row.abs_diff(y) as f32).powi(2));
            hull.clear();
            for x in 0..columns {
                let Some(here) = height(x) else { continue };
                let mut start = f32::MIN;
                while let Some((other, from)) = hull.last().copied() {
                    let there = height(other).unwrap_or(0.0);
                    let (a, b) = (other as f32, x as f32);
                    start = (here + b * b - there - a * a) / (2.0 * (b - a));
                    if start > from {
                        break;
                    }
                    hull.pop();
                    start = f32::MIN;
                }
                hull.push((x, start));
            }
            let mut next = 0;
            for x in 0..columns {
                while next + 1 < hull.len() && hull[next + 1].1 <= x as f32 {
                    next += 1;
                }
                result[y * columns + x] = hull.get(next).and_then(|(column, _)| {
                    let row = in_column[y * columns + column]?;
                    let distance = (column.abs_diff(x) as f32).hypot(row.abs_diff(y) as f32) * self.cell;
                    Some((row * columns + column, distance))
                });
            }
        }
        result
    }
}
