//! The floors and walls of an area.

use std::sync::Arc;

use ke_formats::{WalkBoxContent, WalkFace, Walkmesh};
use ke_math::Vec3;

/// The walkmeshes of an area's rooms, in the order of its layout. They never change.
///
/// Doors and placeables have meshes of their own, which stand in the way depending on their state. Those aren't in here.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    rooms: Vec<Arc<Walkmesh>>,
    /// The surfaces that end a line of sight, one bit for each row of `surfacemat.2da`.
    opaque: u64,
}

impl Ground {
    /// Puts rooms together. `opaque` tells the surfaces that nobody sees through.
    pub fn new(rooms: Vec<Arc<Walkmesh>>, opaque: impl IntoIterator<Item = u32>) -> Self {
        let bits = opaque.into_iter().filter_map(|surface| 1_u64.checked_shl(surface));
        Self { rooms, opaque: bits.fold(0, |all, bit| all | bit) }
    }

    /// Where the view from one point to another ends, when a wall is in the way (K1 0x0050c330).
    ///
    /// A face only stops it from its front, so two creatures don't always see each other both ways.
    pub fn view_ends(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        let mut end = to;
        for room in &self.rooms {
            end = self.first_hit(room, from, end).unwrap_or(end);
        }
        (end != to).then_some(end)
    }

    /// K1 0x00580920.
    fn first_hit(&self, room: &Walkmesh, from: Vec3, to: Vec3) -> Option<Vec3> {
        let mut hit = None;
        let mut open = vec![0];
        while let Some(index) = open.pop() {
            let Some(node) = room.boxes.get(index as usize) else { continue };
            let end = hit.unwrap_or(to);
            if !is_crossed(node.min, node.max, from, end) {
                continue;
            }
            match node.content {
                WalkBoxContent::Boxes { children, .. } => open.extend(children),
                WalkBoxContent::Face(face) => {
                    let face = &room.faces[face as usize];
                    let is_opaque = 1_u64.checked_shl(face.surface).is_some_and(|bit| self.opaque & bit != 0);
                    if is_opaque && let Some(point) = pierced(room, face, from, end) {
                        hit = Some(point);
                    }
                }
            }
        }
        hit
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
fn pierced(room: &Walkmesh, face: &WalkFace, from: Vec3, to: Vec3) -> Option<Vec3> {
    let corners = face.vertices.map(|vertex| room.vertices[vertex as usize]);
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
mod tests {
    use ke_formats::WalkBox;

    use super::*;

    /// A wall across the x axis, two metres wide and three high. Its front looks towards smaller x.
    fn wall(x: f32, surface: u32) -> Arc<Walkmesh> {
        let vertices =
            vec![Vec3::new(x, 1.0, 0.0), Vec3::new(x, -1.0, 0.0), Vec3::new(x, -1.0, 3.0), Vec3::new(x, 1.0, 3.0)];
        let face = |vertices| WalkFace { vertices, surface, normal: Vec3::NEG_X, distance: x };
        let (min, max) = (vertices[1], vertices[3]);
        let boxed = |content| WalkBox { min, max, content };
        let both = WalkBoxContent::Boxes { children: [1, 2], first_when: 1 };
        Arc::new(Walkmesh {
            in_area: true,
            position: Vec3::ZERO,
            use_points: [Vec3::ZERO; 2],
            faces: vec![face([0, 1, 2]), face([0, 2, 3])],
            boxes: vec![boxed(both), boxed(WalkBoxContent::Face(0)), boxed(WalkBoxContent::Face(1))],
            vertices,
            neighbours: Vec::new(),
            borders: Vec::new(),
        })
    }

    #[test]
    fn a_wall_ends_the_view_from_its_front() {
        let ground = Ground::new(vec![wall(5.0, 7), wall(3.0, 7)], [7]);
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
    }

    #[test]
    fn one_can_see_through_some_surfaces() {
        let ground = Ground::new(vec![wall(3.0, 7)], [4]);
        assert_eq!(ground.view_ends(Vec3::ZERO, Vec3::X * 9.0), None);
    }
}
