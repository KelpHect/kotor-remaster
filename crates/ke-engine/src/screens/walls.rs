//! What stands in the way of the camera.

use ke_anim::{Moment, Pose, Skeleton};
use ke_assets::{Assets, Hold, Priority, Rig, Shape};
use ke_formats::{Lyt, ResId, ResRef, ResType};
use ke_game::Content;
use ke_jobs::{Background, Requests};
use ke_math::{Affine3, Segment, Vec3};

/// The faces of all rooms of an area.
#[derive(Debug, Default)]
pub struct Walls {
    /// Three corners each, counter-clockwise when seen from the front.
    faces: Vec<[Vec3; 3]>,
    /// The upper left cell of the grid that lies over the area, and how many there are in a row and in a column.
    first: [i32; 2],
    size: [usize; 2],
    /// Where the faces of each cell begin in the list after it, and at last its end.
    cells: Vec<u32>,
    listed: Vec<u32>,
}

/// How long a side of a cell is, in metres. The camera looks at a few of them.
const CELL: f32 = 3.0;

/// The row of `surfacemat.2da` that lets everything through (K1 0x0063b050 leaves out this bit).
const OPEN: u32 = 30;

impl Walls {
    /// Sorts faces into the grid.
    pub fn new(faces: Vec<[Vec3; 3]>) -> Self {
        let cell = |point: Vec3| [point.x, point.y].map(|place| (place / CELL).floor() as i32);
        let corners = || faces.iter().flatten().copied();
        let Some((low, high)) = corners().zip(corners()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))) else {
            return Self::default();
        };
        let (first, last) = (cell(low), cell(high));
        let size = [0, 1].map(|axis| (last[axis] - first[axis]) as usize + 1);
        let mut this = Self { faces, first, size, cells: vec![0; size[0] * size[1] + 1], listed: Vec::new() };
        // First how many faces each cell has, then where they are.
        let spans: Vec<[Vec3; 2]> = this.faces.iter().map(|[a, b, c]| [a.min(*b).min(*c), a.max(*b).max(*c)]).collect();
        for [low, high] in &spans {
            for cell in this.between(*low, *high).collect::<Vec<_>>() {
                this.cells[cell + 1] += 1;
            }
        }
        for cell in 1..this.cells.len() {
            this.cells[cell] += this.cells[cell - 1];
        }
        this.listed = vec![0; this.cells[this.cells.len() - 1] as usize];
        let mut next = this.cells.clone();
        for (face, [low, high]) in (0..).zip(&spans) {
            for cell in this.between(*low, *high).collect::<Vec<_>>() {
                this.listed[next[cell] as usize] = face;
                next[cell] += 1;
            }
        }
        this
    }

    /// The cells under a box.
    fn between(&self, low: Vec3, high: Vec3) -> impl Iterator<Item = usize> + use<> {
        let (first, [width, height]) = (self.first, self.size);
        let range = move |axis: usize, sides: usize| {
            let place = |point: Vec3| (point[axis] / CELL).floor() as i32 - first[axis];
            place(low).max(0)..place(high).min(sides as i32 - 1) + 1
        };
        let columns = range(0, width);
        range(1, height).flat_map(move |y| columns.clone().map(move |x| y as usize * width + x as usize))
    }

    /// Where a line ends, when the front of a face is in its way.
    pub fn end(&self, line: Segment) -> Option<Vec3> {
        let cells = self.between(line.from.min(line.to), line.from.max(line.to));
        let faces = cells.flat_map(|cell| &self.listed[self.cells[cell] as usize..self.cells[cell + 1] as usize]);
        let share = faces.filter_map(|face| line.meets(self.faces[*face as usize])).reduce(f32::min)?;
        Some(line.at(share))
    }
}

/// The walls of the area that is on the display. They are there a moment after its rooms.
#[derive(Debug)]
pub struct Rooms {
    area: ResRef,
    /// Those that are still loading, and where they stand.
    loading: Vec<(Hold<Shape>, Hold<Rig>, Vec3)>,
    building: Requests<Walls>,
    walls: Walls,
}

impl Rooms {
    pub fn new(workers: &Background) -> Self {
        Self { area: ResRef::default(), loading: Vec::new(), building: workers.requests(), walls: Walls::default() }
    }

    /// The walls of an area, as far as they are known.
    pub fn of(&mut self, area: ResRef, content: &Content, assets: &Assets) -> &Walls {
        if self.area != area {
            (self.area, self.walls) = (area, Walls::default());
            let layout = content.get::<Lyt>(ResId::new(area, ResType::LYT));
            let rooms = layout.map(|layout| layout.rooms.as_slice()).unwrap_or_default();
            let hold = |room: &ke_formats::LytModel| {
                let name = room.model.as_str();
                let shape = assets.hold(assets.handle::<Shape>(name), Priority::Soon);
                (shape, assets.hold(assets.handle::<Rig>(name), Priority::Soon), room.position)
            };
            self.loading = rooms.iter().map(hold).collect();
            while self.building.take_ready().is_some() {}
        }
        let is_there = |(shape, rig, _): &(Hold<Shape>, Hold<Rig>, Vec3)| {
            assets.is_complete(shape.handle()) && assets.is_complete(rig.handle())
        };
        if !self.loading.is_empty() && self.loading.iter().all(is_there) {
            let rooms = self.loading.drain(..).filter_map(|(shape, rig, place)| {
                Some((shape.get().shown()?, assets.rigs(rig.handle())?.first()?.clone(), place))
            });
            let rooms: Vec<_> = rooms.collect();
            self.building.ask(move || {
                let faces = rooms.iter().flat_map(|(shape, model, place)| {
                    let skeleton = Skeleton::new(model.clone(), &[]);
                    let mut nodes = vec![Affine3::IDENTITY; model.nodes.len()];
                    Pose::new(&skeleton, &[], None, Moment::default()).places(&mut nodes);
                    faces(shape, &nodes, *place)
                });
                Walls::new(faces.collect())
            });
        }
        if let Some(walls) = self.building.take_ready() {
            self.walls = walls;
        }
        &self.walls
    }
}

/// The faces of a room in the space of the area.
fn faces(shape: &Shape, nodes: &[Affine3], place: Vec3) -> Vec<[Vec3; 3]> {
    let mut faces = Vec::new();
    for part in &shape.parts {
        let Some(node) = nodes.get(part.node as usize) else { continue };
        let is_open = |face: usize| part.ground.as_ref().is_some_and(|ground| ground.surfaces[face] & 31 == OPEN);
        let corner = |index: u16| node.transform_point3(part.positions[usize::from(index)]) + place;
        let solid = part.triangles.iter().enumerate().filter(|(face, _)| !is_open(*face));
        faces.extend(solid.map(|(_, triangle)| triangle.map(corner)));
    }
    faces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ends_at_the_nearest_wall_that_faces_it() {
        // Two walls across the way to the east, 10 metres wide and high, and one that looks the other way.
        let wall = |x: f32| [Vec3::new(x, -5.0, 0.0), Vec3::new(x, -5.0, 10.0), Vec3::new(x, 5.0, 0.0)];
        let turned = |x| {
            let [a, b, c] = wall(x);
            [a, c, b]
        };
        let walls = Walls::new(vec![wall(20.0), wall(12.5), turned(7.0)]);
        let end = |from: [f32; 3], to: [f32; 3]| {
            walls.end(Segment { from: from.into(), to: to.into() }).map(|end| end.to_array())
        };
        assert_eq!(end([0.0, -1.0, 2.0], [30.0, -1.0, 2.0]), Some([12.5, -1.0, 2.0]));
        assert_eq!(end([13.0, -1.0, 2.0], [30.0, -1.0, 2.0]), Some([20.0, -1.0, 2.0]));
        assert_eq!(end([0.0, -1.0, 2.0], [12.0, -1.0, 2.0]), None, "it ends before the wall");
        assert_eq!(end([10.0, -1.0, 2.0], [0.0, -1.0, 2.0]), Some([7.0, -1.0, 2.0]), "the other way");
        assert_eq!(end([0.0, 4.0, 9.0], [30.0, 4.0, 9.0]), None, "beside the triangle");
        assert_eq!(Walls::default().end(Segment { from: Vec3::ZERO, to: Vec3::X }), None);
    }
}
