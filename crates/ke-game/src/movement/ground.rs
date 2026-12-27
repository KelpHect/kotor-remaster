//! The floors and walls of an area.

use std::sync::Arc;

use ke_formats::{WalkEdge, WalkFace, Walkmesh};
use ke_math::{Vec2, Vec3};

use super::faces::{Face, Faces};

/// The walkmeshes of an area's rooms, in the order of its layout. They never change.
///
/// Doors and placeables have meshes of their own, which stand in the way depending on their state. Those aren't in here.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    /// Rooms name each other by number, so one without a mesh has its place, too.
    rooms: Vec<Option<Room>>,
}

/// What the surfaces of `surfacemat.2da` do, one bit for each row.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surfaces {
    /// They end a line of sight.
    pub opaque: u64,
    /// They stop a body that comes from the side.
    pub solid: u64,
}

/// The floor at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floor {
    /// The number of the room in the layout.
    pub room: usize,
    /// What it is made of: the row in `surfacemat.2da`.
    pub surface: u32,
    pub height: f32,
    /// The direction in which it looks, of length 1.
    pub normal: Vec3,
}

#[derive(Clone, Debug)]
struct Room {
    /// The faces one can walk on, by number.
    floor: Vec<Face>,
    /// What each of them is made of.
    surfaces: Vec<u32>,
    /// What lies beyond the three sides of each of them.
    beyond: Vec<[Beyond; 3]>,
    /// The same faces by place.
    ground: Faces,
    walls: Faces,
    opaque: Faces,
}

/// What lies beyond the side of a floor face.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beyond {
    /// The floor goes on in this room.
    Floor(WalkEdge),
    /// Another room.
    Room(u32),
    /// Nothing to stand on.
    Nothing,
}

/// The part of a line over the floor that lies in one room.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stretch<'a> {
    /// What stops a body in this room.
    pub walls: &'a Faces,
    /// Where it begins and ends, on the floor.
    pub from: Vec3,
    pub to: Vec3,
    /// The lowest and the highest point of the floor under it.
    pub low: f32,
    pub high: f32,
    /// How the line goes on.
    pub next: Next,
}

/// How a line goes on after a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// This was its end.
    Arrived,
    /// In the room with this number.
    Room(u32),
    /// The floor ends.
    Nothing,
}

/// The walls of a plain that has none.
static NO_WALLS: Faces = Faces::EMPTY;

impl Stretch<'static> {
    /// A line over an endless plain at height 0.
    pub fn on_a_plain(from: Vec2, to: Vec2) -> Self {
        let (from, to) = (from.extend(0.0), to.extend(0.0));
        Self { walls: &NO_WALLS, from, to, low: 0.0, high: 0.0, next: Next::Arrived }
    }
}

/// When there is nothing to stand on exactly at a point, the original looks again this far beside it (K1 0x00581530).
const BESIDE: Vec2 = Vec2::splat(0.000_707_1);

impl Surfaces {
    fn has(bits: u64, surface: u32) -> bool {
        1_u64.checked_shl(surface).is_some_and(|bit| bits & bit != 0)
    }
}

impl Ground {
    /// Puts rooms together. A room without a mesh is `None`.
    pub fn new(rooms: impl IntoIterator<Item = Option<Arc<Walkmesh>>>, surfaces: Surfaces) -> Self {
        Self { rooms: rooms.into_iter().map(|mesh| Some(Room::new(&*mesh?, surfaces))).collect() }
    }

    /// Whether nobody can stand anywhere, because no room has a mesh.
    pub fn is_empty(&self) -> bool {
        self.rooms.iter().all(Option::is_none)
    }

    /// Where the view from one point to another ends, when a wall is in the way (K1 0x0050c330).
    ///
    /// A face only stops it from its front, so two creatures don't always see each other both ways.
    pub fn view_ends(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        let mut end = None;
        for room in self.rooms.iter().flatten() {
            for face in room.opaque.near(|min, max| is_crossed(min, max, from, to)) {
                end = pierced(&face.corners, from, end.unwrap_or(to)).or(end);
            }
        }
        end
    }

    /// The floor at a point: the highest one in the first room that has any there (K1 0x004bb600).
    pub fn floor(&self, point: Vec2) -> Option<Floor> {
        let (room, own, face) = self.rooms.iter().enumerate().find_map(|(number, room)| {
            let room = room.as_ref()?;
            Some((number, room, room.floor_at(point)?))
        })?;
        let [a, b, c] = face.corners;
        let normal = (b - a).cross(c - a).try_normalize().unwrap_or(Vec3::Z);
        Some(Floor { room, surface: own.surfaces[face.number as usize], height: face.height(point), normal })
    }

    /// Its height at a point (K1 0x004bc380).
    pub fn height(&self, point: Vec2) -> Option<f32> {
        self.face(point).map(|(_, face)| face.height(point))
    }

    fn face(&self, point: Vec2) -> Option<(&Room, Face)> {
        self.rooms.iter().flatten().find_map(|room| Some((room, room.floor_at(point)?)))
    }

    /// Follows a line over the floor, room by room. It begins in the first room that has a floor under `from`; without one
    /// there is no stretch.
    pub(super) fn stretches(&self, from: Vec2, to: Vec2) -> impl Iterator<Item = Stretch<'_>> {
        let direction = (to - from).normalize_or_zero();
        let mut place = self.face(from).map(|(room, face)| (room, face, from));
        // No room of the games is entered twice by a line that often.
        let mut left = 2 * self.rooms.len();
        std::iter::from_fn(move || {
            let (room, face, start) = place.take()?;
            let stretch = room.follow(face.number, start, to);
            left = left.checked_sub(1)?;
            if let Next::Room(next) = stretch.next {
                let start = stretch.to.truncate();
                place = self.rooms.get(next as usize).and_then(Option::as_ref).and_then(|room| {
                    // The rooms don't fit together to the last bit.
                    let face = room.floor_at(start).or_else(|| room.floor_at(start + direction * 0.001))?;
                    Some((room, face, start))
                });
            }
            Some(stretch)
        })
    }
}

impl Room {
    fn new(mesh: &Walkmesh, surfaces: Surfaces) -> Self {
        let corners = |face: &WalkFace| face.vertices.map(|vertex| mesh.vertices[vertex as usize]);
        let faces = || (0..).zip(&mesh.faces).map(|(number, face)| (face, Face { number, corners: corners(face) }));
        // The faces of the floor come first, and only they have neighbours.
        let floor_count = mesh.neighbours.len();
        let floor: Vec<Face> = faces().take(floor_count).map(|(_, face)| face).collect();
        let mut beyond: Vec<[Beyond; 3]> =
            mesh.neighbours.iter().map(|sides| sides.map(|side| side.map_or(Beyond::Nothing, Beyond::Floor))).collect();
        for border in mesh.borders.iter().flatten() {
            if let (Some(sides), Some(room)) = (beyond.get_mut(border.edge.face as usize), border.room) {
                sides[border.edge.side as usize] = Beyond::Room(room);
            }
        }
        let with = |bits: u64, skipped: usize| {
            let faces = faces().skip(skipped).filter(|(face, _)| Surfaces::has(bits, face.surface));
            Faces::new(faces.map(|(_, face)| face).collect())
        };
        Self {
            ground: Faces::new(floor.clone()),
            surfaces: mesh.faces.iter().take(floor_count).map(|face| face.surface).collect(),
            floor,
            beyond,
            walls: with(surfaces.solid, floor_count),
            opaque: with(surfaces.opaque, 0),
        }
    }

    fn floor_at(&self, point: Vec2) -> Option<Face> {
        let (face, _) = self.ground.highest(point).or_else(|| self.ground.highest(point + BESIDE))?;
        Some(*face)
    }

    /// Follows a line from a point on a face as far as the floor of this room goes (K1 0x00584220).
    fn follow(&self, face: u32, from: Vec2, to: Vec2) -> Stretch<'_> {
        let way = to - from;
        let (mut number, mut entered, mut along) = (face, None, 0.0_f32);
        let start = from.extend(self.floor[number as usize].height(from));
        let mut stretch =
            Stretch { walls: &self.walls, from: start, to: start, low: start.z, high: start.z, next: Next::Arrived };
        // Every face comes once at most.
        for _ in 0..self.floor.len() {
            let face = &self.floor[number as usize];
            // The side through which the line leaves the face, unless it ends in it.
            let leaves = (0..3).filter(|side| Some(*side) != entered).filter_map(|side| {
                let (a, b) = (face.corners[side].truncate(), face.corners[(side + 1) % 3].truncate());
                let edge = b - a;
                let rate = edge.perp_dot(way);
                if rate >= 0.0 || edge.perp_dot(to - a) >= 0.0 {
                    return None;
                }
                let crossed = edge.perp_dot(from - a) / -rate;
                // How far beside the side itself the line crosses its extension.
                let on_edge = (from + way * crossed - a).dot(edge) / edge.length();
                let beside = (-on_edge).max(on_edge - edge.length()).max(0.0);
                Some((side, crossed, if beside < 0.001 { 0.0 } else { beside }))
            });
            // Some faces are as thin as a line. Then all sides are crossed in the same place, but only one is there.
            let side = leaves.min_by(|a, b| a.2.total_cmp(&b.2).then(a.1.total_cmp(&b.1)));
            along = side.map_or(1.0, |(_, crossed, _)| crossed.clamp(along, 1.0));
            let point = if side.is_some() { from + way * along } else { to };
            let height = face.height(point);
            stretch.to = point.extend(height);
            (stretch.low, stretch.high) = (stretch.low.min(height), stretch.high.max(height));
            let Some((side, ..)) = side else { return stretch };
            match self.beyond[number as usize][side] {
                Beyond::Floor(edge) => (number, entered) = (edge.face, Some(edge.side as usize)),
                Beyond::Room(room) => return Stretch { next: Next::Room(room), ..stretch },
                Beyond::Nothing => return Stretch { next: Next::Nothing, ..stretch },
            }
        }
        Stretch { next: Next::Nothing, ..stretch }
    }
}

/// Whether a line touches a box.
fn is_crossed(min: Vec3, max: Vec3, from: Vec3, to: Vec3) -> bool {
    let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
    let way = to - from;
    for (min, max, from, way) in
        [(min.x, max.x, from.x, way.x), (min.y, max.y, from.y, way.y), (min.z, max.z, from.z, way.z)]
    {
        if way == 0.0 {
            if from < min || from > max {
                return false;
            }
        } else {
            let (a, b) = ((min - from) / way, (max - from) / way);
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
    }
    enter <= leave
}

/// Where a line goes through a face from its front to its back (K1 0x004ab9d0).
fn pierced(corners: &[Vec3; 3], from: Vec3, to: Vec3) -> Option<Vec3> {
    let normal = (corners[1] - corners[0]).cross(corners[2] - corners[1]).try_normalize()?;
    let (before, behind) = (normal.dot(from - corners[0]), normal.dot(to - corners[0]));
    if before < 0.0 || behind > 0.0 || before == behind {
        return None;
    }
    let point = from.lerp(to, before / (before - behind));
    let is_inside = (0..3).all(|side| {
        let (start, end) = (corners[side], corners[(side + 1) % 3]);
        (end - start).cross(point - start).dot(normal) >= 0.0
    });
    is_inside.then_some(point)
}

#[cfg(test)]
pub(super) mod tests {
    use ke_formats::WalkBorder;

    use super::*;
    use crate::movement::sweep::Sweep;

    const FLOOR: u32 = 1;
    const WALL: u32 = 7;
    const GLASS: u32 = 16;
    pub const SURFACES: Surfaces = Surfaces { opaque: 1 << WALL, solid: 1 << WALL | 1 << GLASS };

    fn face(vertices: [u32; 3], surface: u32) -> WalkFace {
        WalkFace { vertices, surface, normal: Vec3::Z, distance: 0.0 }
    }

    fn mesh(vertices: Vec<Vec3>, faces: Vec<WalkFace>, neighbours: Vec<[Option<WalkEdge>; 3]>) -> Walkmesh {
        Walkmesh {
            in_area: true,
            position: Vec3::ZERO,
            use_points: [Vec3::ZERO; 2],
            vertices,
            faces,
            neighbours,
            boxes: Vec::new(),
            borders: Vec::new(),
        }
    }

    /// A wall across the x axis, two metres wide and three high. Its front looks towards smaller x.
    fn wall(x: f32, surface: u32) -> Option<Arc<Walkmesh>> {
        let vertices =
            vec![Vec3::new(x, 1.0, 0.0), Vec3::new(x, -1.0, 0.0), Vec3::new(x, -1.0, 3.0), Vec3::new(x, 1.0, 3.0)];
        Some(Arc::new(mesh(vertices, vec![face([0, 1, 2], surface), face([0, 2, 3], surface)], Vec::new())))
    }

    /// A room of ten by four metres that begins at `x` and rises by a metre. Its far end leads to the room `next`. A wall
    /// stands in it a metre from the end, on the left half.
    pub fn room(x: f32, z: f32, next: Option<u32>) -> Option<Arc<Walkmesh>> {
        let corner = |along: f32, y: f32| Vec3::new(x + along, y, z + along * 0.1);
        let up = Vec3::Z * 3.0;
        let (foot, end) = (corner(9.0, 0.0), corner(9.0, 2.0));
        let floor = [corner(0.0, -2.0), corner(10.0, -2.0), corner(10.0, 2.0), corner(0.0, 2.0)];
        let vertices = floor.into_iter().chain([foot, end, end + up, foot + up]).collect();
        let faces =
            vec![face([0, 1, 2], FLOOR), face([0, 2, 3], FLOOR), face([4, 5, 6], GLASS), face([4, 6, 7], GLASS)];
        let edge = |face, side| Some(WalkEdge { face, side });
        let mut mesh = mesh(vertices, faces, vec![[None, None, edge(1, 0)], [edge(0, 2), None, None]]);
        mesh.borders = vec![vec![WalkBorder { edge: WalkEdge { face: 0, side: 1 }, room: next }]];
        Some(Arc::new(mesh))
    }

    #[test]
    fn a_wall_ends_the_view_from_its_front() {
        let ground = Ground::new([wall(5.0, WALL), None, wall(3.0, WALL)], SURFACES);
        // Along the x axis, at this place beside it and this height. The end is given in centimetres.
        let view = |from: f32, to: f32, y: f32, z: f32| {
            let end = ground.view_ends(Vec3::new(from, y, z), Vec3::new(to, y, z));
            end.map(|end| (end.x * 100.0).round() as i32)
        };
        assert_eq!(view(0.0, 9.0, 0.0, 1.5), Some(300), "the nearer one");
        assert_eq!(view(0.0, 9.0, 0.5, 1.0), Some(300), "the other face of the wall");
        assert_eq!(view(9.0, 0.0, 0.0, 1.5), None, "from behind");
        assert_eq!(view(0.0, 9.0, 0.0, 4.0), None, "over it");
        assert_eq!(view(0.0, 9.0, 2.0, 1.5), None, "beside it");
        assert_eq!(view(0.0, 2.9, 0.0, 1.5), None, "in front of it");
        let glass = Ground::new([wall(3.0, GLASS)], SURFACES);
        assert_eq!(glass.view_ends(Vec3::ZERO, Vec3::X * 9.0), None, "one can see through some surfaces");
    }

    #[test]
    fn the_floor_has_a_height_where_there_is_one() {
        let ground = Ground::new([room(0.0, 5.0, None)], SURFACES);
        let height = |x: f32, y: f32| ground.height(Vec2::new(x, y)).map(|height| (height * 100.0).round() as i32);
        assert_eq!([height(5.0, 1.0), height(5.0, -1.0), height(0.0, 0.0)], [Some(550), Some(550), Some(500)]);
        assert_eq!([height(-1.0, 0.0), height(5.0, 2.5)], [None, None]);
        let floor = Ground::new([None, room(0.0, 5.0, None)], SURFACES).floor(Vec2::new(5.0, 1.0)).expect("a floor");
        assert_eq!((floor.room, floor.surface, floor.height), (1, FLOOR, 5.5));
        let slope = Vec3::new(-0.1, 0.0, 1.0).normalize();
        assert!(floor.normal.distance(slope) < 1e-5, "{floor:?}");
    }

    /// What a line meets: for each room its ends, its heights, whether its walls stop a body, and how it goes on.
    #[test]
    fn a_line_goes_from_room_to_room_until_the_floor_ends() {
        let ground = Ground::new([room(0.0, 0.0, Some(2)), None, room(10.0, 1.0, None)], SURFACES);
        let follow = |from: Vec2, to: Vec2| -> Vec<(i32, i32, i32, Next)> {
            let round = |value: f32| (value * 100.0).round() as i32;
            let stretches = ground.stretches(from, to);
            stretches.map(|part| (round(part.from.x), round(part.to.x), round(part.high), part.next)).collect()
        };
        let (from, to) = (Vec2::new(1.0, -1.0), Vec2::new(15.0, -1.0));
        assert_eq!(follow(from, to), [(100, 1000, 100, Next::Room(2)), (1000, 1500, 150, Next::Arrived)]);
        assert_eq!(follow(from, Vec2::new(1.0, 5.0)), [(100, 100, 10, Next::Nothing)], "over the edge");
        assert_eq!(follow(Vec2::new(-1.0, 0.0), to), [], "nobody stands there");
        let last = follow(from, Vec2::new(25.0, -1.0)).pop();
        assert_eq!(last, Some((1000, 2000, 200, Next::Nothing)));
    }

    /// As before the door to the Overseer in the refugee quarter of Nar Shaddaa, where two of the faces are lines.
    #[test]
    fn a_line_leaves_a_face_without_an_area_where_it_crosses_it() {
        let vertices = [(-4.0, -4.0), (4.0, 0.0), (-4.0, 0.0), (2.0, 0.0), (-3.0, 0.0)];
        let vertices = vertices.map(|(x, y)| Vec3::new(x, y, 0.0)).to_vec();
        let faces = vec![face([0, 1, 2], FLOOR), face([1, 3, 2], FLOOR), face([3, 4, 2], FLOOR)];
        let edge = |face, side| Some(WalkEdge { face, side });
        let neighbours = vec![[None, edge(1, 2), None], [None, edge(2, 2), edge(0, 1)], [None, None, edge(1, 1)]];
        let mut first = mesh(vertices, faces, neighbours);
        first.borders = vec![vec![WalkBorder { edge: WalkEdge { face: 2, side: 0 }, room: Some(1) }]];
        let ground = Ground::new([Some(Arc::new(first)), room(-5.0, 0.0, None)], SURFACES);
        let next = |x: f32| ground.stretches(Vec2::new(x, -0.25), Vec2::new(x, 1.0)).next().map(|part| part.next);
        assert_eq!([next(0.0), next(3.0)], [Some(Next::Room(1)), Some(Next::Nothing)]);
    }

    /// As between the elevator and the south of the Upper City on Taris.
    #[test]
    fn a_wall_beside_a_passage_stops_nobody_who_steps_over_its_line() {
        let upright = |from: f32, to: f32| {
            let [a, b] = [from, to].map(|x| Vec3::new(x, 0.0, 0.0));
            Face { number: 0, corners: [a, b, b + Vec3::Z * 3.0] }
        };
        let walls = Faces::new(vec![upright(-6.0, -4.0), upright(4.0, 6.0)]);
        let steps = |x: f32| Sweep::new(Vec2::new(x, 0.0), Vec3::new(x, -0.1, 0.0), 0.3, -0.1, 1.9).expect("a way");
        assert_eq!([0.0, 5.0].map(|x| steps(x).is_stopped(&walls)), [false, true]);
    }

    #[test]
    fn walls_stop_bodies_also_those_one_can_see_through() {
        let ground = Ground::new([room(0.0, 0.0, None)], SURFACES);
        let stops = |y: f32, radius: f32| {
            let stretch = ground.stretches(Vec2::new(5.0, y), Vec2::new(9.5, y)).next().expect("a floor");
            let (low, high) = (stretch.low - 0.1, stretch.high + 1.9);
            let sweep = Sweep::new(stretch.from.truncate(), stretch.to, radius, low, high).expect("a way");
            sweep.is_stopped(stretch.walls)
        };
        assert_eq!([stops(1.0, 0.3), stops(-1.0, 0.3), stops(-0.2, 0.3), stops(-0.2, 0.1)], [true, false, true, false]);
    }
}
