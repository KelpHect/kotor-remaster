use std::sync::{Arc, OnceLock};

use ke_math::Vec3;

/// The faces of the walkmeshes of an area's rooms, for what bounces off them and for what they hide.
///
/// Only the front of a face counts: a segment crosses it when it starts before the face and ends behind it (K1 0x004ab750).
/// Particles don't bounce off creatures and other objects (K1 0x0049b380 makes the test for rooms alone).
#[derive(Clone, Debug, Default)]
pub struct Surfaces {
    rooms: Vec<Room>,
}

/// The faces of one room.
#[derive(Clone, Debug)]
struct Room {
    bounds: Bounds,
    parts: Arc<[Part]>,
}

/// Faces that belong together. Few parts of an area ever get to be tested, so each is sorted when it first has to be.
#[derive(Debug)]
struct Part {
    bounds: Bounds,
    faces: Vec<[Vec3; 3]>,
    tree: OnceLock<Tree>,
}

/// Faces that were sorted into boxes.
#[derive(Debug, Default)]
struct Tree {
    /// The first box contains all others; the children of a box follow it.
    boxes: Vec<FaceBox>,
    faces: Vec<Face>,
}

/// Where a segment meets a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The point.
    pub position: Vec3,
    /// Where the face looks.
    pub normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct FaceBox {
    bounds: Bounds,
    /// The first face when there are any in the box itself, or else the second child. The first child comes right after
    /// the box.
    next: u32,
    faces: u32,
}

/// A triangle that is hit from the front.
#[derive(Clone, Copy, Debug)]
pub(super) struct Face {
    corners: [Vec3; 3],
    normal: Vec3,
}

/// Boxes with this many faces aren't divided any further.
const FEW: usize = 4;

/// How far outside of an edge a crossing still counts.
const EDGE: f32 = 1e-5;

impl Surfaces {
    /// Adds a room. Each of its parts has faces whose corners go against the clock when seen from the front.
    pub fn add_room(&mut self, parts: impl IntoIterator<Item = Vec<[Vec3; 3]>>) {
        let part = |faces: Vec<[Vec3; 3]>| {
            let bounds = Bounds::around(faces.as_flattened().iter().copied());
            Part { bounds, faces, tree: OnceLock::new() }
        };
        let parts: Arc<[Part]> = parts.into_iter().map(part).collect();
        let bounds = Bounds::around(parts.iter().flat_map(|part| [part.bounds.min, part.bounds.max]));
        self.rooms.push(Room { bounds, parts });
    }

    /// The first face on the way from one point to another.
    pub fn first_hit(&self, from: Vec3, to: Vec3) -> Option<Hit> {
        let mut nearest = None;
        let mut end = 1.0;
        self.visit(from, to, |face, share| {
            if share <= end {
                (nearest, end) = (Some(face.normal), share);
            }
            Some(end)
        });
        nearest.map(|normal| Hit { position: from + (to - from) * end, normal })
    }

    /// Whether there is any face on the way.
    pub fn blocks(&self, from: Vec3, to: Vec3) -> bool {
        let mut blocked = false;
        self.visit(from, to, |_, _| {
            blocked = true;
            None
        });
        blocked
    }

    /// Calls `found` with every face on the way and the share of the way to it. It returns the share up to which the
    /// search goes on, or `None` to end it.
    fn visit(&self, from: Vec3, to: Vec3, mut found: impl FnMut(&Face, f32) -> Option<f32>) {
        let inverse = Vec3::ONE / (to - from);
        let mut end = Some(1.0);
        for room in &self.rooms {
            for part in room.parts.iter() {
                let Some(rest) = end else { return };
                if !room.bounds.is_met(from, inverse, rest) {
                    break;
                }
                if part.bounds.is_met(from, inverse, rest) {
                    end = part.tree.get_or_init(|| Tree::new(&part.faces)).visit([from, to], inverse, rest, &mut found);
                }
            }
        }
    }
}

impl Tree {
    /// Sorts faces. Those without an area are left out.
    fn new(faces: &[[Vec3; 3]]) -> Self {
        let mut tree = Self { boxes: Vec::new(), faces: faces.iter().copied().filter_map(Face::new).collect() };
        if !tree.faces.is_empty() {
            tree.divide(0, tree.faces.len());
        }
        tree
    }

    /// Does the work of [`Surfaces::visit`] up to the share `end`, and returns what is left of it.
    fn visit(
        &self,
        [from, to]: [Vec3; 2],
        inverse: Vec3,
        mut end: f32,
        found: &mut impl FnMut(&Face, f32) -> Option<f32>,
    ) -> Option<f32> {
        // Each division halves the faces, so 32 levels hold more than there can be.
        let mut open = [0; 32];
        let mut count = usize::from(!self.boxes.is_empty());
        while count > 0 {
            count -= 1;
            let index = open[count] as usize;
            let around = &self.boxes[index];
            if !around.bounds.is_met(from, inverse, end) {
                continue;
            }
            if around.faces == 0 {
                open[count] = around.next;
                open[count + 1] = index as u32 + 1;
                count += 2;
                continue;
            }
            for face in &self.faces[around.next as usize..][..around.faces as usize] {
                if let Some(share) = face.crossing(from, to) {
                    end = found(face, share)?;
                }
            }
        }
        Some(end)
    }

    /// Adds the box around some of the faces and those below it.
    fn divide(&mut self, first: usize, count: usize) {
        let faces = &mut self.faces[first..][..count];
        let bounds = Bounds::around(faces.iter().flat_map(|face| face.corners));
        let index = self.boxes.len();
        self.boxes.push(FaceBox { bounds, next: first as u32, faces: count as u32 });
        if count <= FEW {
            return;
        }
        let size = bounds.max - bounds.min;
        let axis = (0..3).fold(0, |longest, axis| if size[axis] > size[longest] { axis } else { longest });
        let middle = |face: &Face| face.corners.iter().map(|corner| corner[axis]).sum::<f32>();
        faces.select_nth_unstable_by(count / 2, |a, b| middle(a).total_cmp(&middle(b)));
        self.divide(first, count / 2);
        let second = self.boxes.len();
        self.divide(first + count / 2, count - count / 2);
        (self.boxes[index].next, self.boxes[index].faces) = (second as u32, 0);
    }
}

impl Bounds {
    /// Without any points it is a box that nothing meets.
    fn around(points: impl Iterator<Item = Vec3>) -> Self {
        let nothing = Self { min: Vec3::splat(f32::MAX), max: Vec3::splat(f32::MIN) };
        points.fold(nothing, |all, point| Self { min: all.min.min(point), max: all.max.max(point) })
    }

    /// Whether the way from a point goes through it before the share `end`. `inverse` is 1 divided by the way.
    fn is_met(&self, from: Vec3, inverse: Vec3, end: f32) -> bool {
        // Along an axis that the segment doesn't move on, the quotients are infinite, or not numbers on the very border.
        // `min` and `max` pass over those that aren't.
        let (a, b) = ((self.min - from) * inverse, (self.max - from) * inverse);
        let enter = a.min(b).max_element().max(0.0);
        let leave = a.max(b).min_element().min(end);
        enter <= leave
    }
}

impl Face {
    /// Nothing when it has no area.
    pub(super) fn new(corners: [Vec3; 3]) -> Option<Self> {
        let [a, b, c] = corners;
        Some(Self { corners, normal: (b - a).cross(c - a).try_normalize()? })
    }

    /// The share of the way at which a segment goes through the face from its front.
    pub(super) fn crossing(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let [a, ..] = self.corners;
        let (before, behind) = (self.normal.dot(from - a), self.normal.dot(to - a));
        if !(before >= 0.0 && behind <= 0.0 && before != behind) {
            return None;
        }
        let share = before / (before - behind);
        let at = from + (to - from) * share;
        let inside = (0..3).all(|edge| {
            let (start, end) = (self.corners[edge], self.corners[(edge + 1) % 3]);
            (end - start).cross(at - start).dot(self.normal) >= -EDGE
        });
        inside.then_some(share)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A floor of 40 by 40 tiles at height 0, and a wall across it at x = 10 that faces -X.
    fn room() -> Surfaces {
        let tile = |i: usize| {
            let corner = Vec3::new((i % 40) as f32, (i / 40) as f32, 0.0);
            let (right, up) = (corner + Vec3::X, corner + Vec3::Y);
            [[corner, right, up], [right, right + Vec3::Y, up]]
        };
        let (low, high) = (Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 40.0, 5.0));
        let wall = [[low, Vec3::new(10.0, 0.0, 5.0), high], [low, high, Vec3::new(10.0, 40.0, 0.0)]];
        let mut room = Surfaces::default();
        room.add_room([(0..1600).flat_map(tile).collect(), wall.to_vec()]);
        room
    }

    #[test]
    fn the_nearest_face_is_hit() {
        let room = room();
        let hit = room.first_hit(Vec3::new(3.25, 7.5, 2.0), Vec3::new(3.25, 7.5, -2.0)).expect("the floor is there");
        assert_eq!(hit, Hit { position: Vec3::new(3.25, 7.5, 0.0), normal: Vec3::Z });
        // The wall is before the floor on this way.
        let hit = room.first_hit(Vec3::new(8.0, 5.0, 2.0), Vec3::new(14.0, 5.0, -1.0)).expect("the wall is there");
        assert!(hit.position.distance(Vec3::new(10.0, 5.0, 1.0)) < 1e-5 && hit.normal == Vec3::NEG_X, "{hit:?}");
        assert!(room.blocks(Vec3::new(8.0, 5.0, 2.0), Vec3::new(14.0, 5.0, 2.0)));
    }

    #[test]
    fn faces_have_no_back() {
        let room = room();
        assert_eq!(room.first_hit(Vec3::new(3.0, 7.0, -2.0), Vec3::new(3.0, 7.0, 2.0)), None);
        assert!(!room.blocks(Vec3::new(14.0, 5.0, 2.0), Vec3::new(8.0, 5.0, 2.0)));
    }

    #[test]
    fn a_segment_that_ends_before_the_face_misses_it() {
        let room = room();
        assert_eq!(room.first_hit(Vec3::new(3.0, 7.0, 2.0), Vec3::new(3.0, 7.0, 0.01)), None);
        assert_eq!(room.first_hit(Vec3::new(3.0, 7.0, 2.0), Vec3::new(3.0, 7.0, 2.0)), None, "one without a length");
        assert_eq!(room.first_hit(Vec3::new(50.0, 7.0, 2.0), Vec3::new(50.0, 7.0, -2.0)), None, "beside the floor");
        assert_eq!(Surfaces::default().first_hit(Vec3::Z, Vec3::NEG_Z), None);
    }

    #[test]
    fn the_tree_finds_what_a_look_at_every_face_finds() {
        // Faces in all directions, and segments of all lengths between them.
        let mut random = super::super::random::Random::new(3);
        let mut point = |size: f32| Vec3::from_array([(); 3].map(|()| (random.draw() as f32 / 16384.0 - 1.0) * size));
        let faces: Vec<[Vec3; 3]> = (0..500)
            .map(|_| {
                let corner = point(10.0);
                [corner, corner + point(2.0), corner + point(2.0)]
            })
            .collect();
        let mut surfaces = Surfaces::default();
        surfaces.add_room([faces[..100].to_vec(), Vec::new(), faces[100..250].to_vec()]);
        surfaces.add_room([faces[250..].to_vec()]);
        let all = Tree::new(&faces);
        let mut hits = 0;
        for _ in 0..2000 {
            let (from, to) = (point(12.0), point(12.0));
            let crossings = all.faces.iter().filter_map(|face| face.crossing(from, to));
            let nearest = crossings.min_by(f32::total_cmp);
            let hit = surfaces.first_hit(from, to);
            assert_eq!(hit.map(|hit| hit.position), nearest.map(|share| from + (to - from) * share));
            assert_eq!(surfaces.blocks(from, to), nearest.is_some());
            hits += usize::from(hit.is_some());
        }
        assert!((100..1900).contains(&hits), "{hits} of 2000 segments hit something");
    }
}
