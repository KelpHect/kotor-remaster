//! What a path meets on its way through a step.

use ke_formats::model::{Mesh, Model};
use ke_math::Vec3;

use super::body::Body;
use super::course::Course;
use super::rig::Rig;

/// Where a path meets a model.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hit {
    /// The place in the area.
    pub point: Vec3,
    /// Which way the face looks that it meets.
    pub normal: Vec3,
    /// The name of the node that has the face.
    pub part: Box<str>,
}

/// The first face that a path meets on a node of a model or on what hangs below that node, or on the whole model when no
/// node is named (K1 0x0043e930, 0x004429d0). Nothing when the model has no such node.
pub(super) fn meet(body: &Body, course: &Course, node: Option<&str>, from: Vec3, to: Vec3) -> Option<Hit> {
    let rig = course.rig(body.model)?;
    let model = rig.model();
    let top = node.map_or(Some(0), |name| model.find_node(name))?;
    // A clip may move the boxes. Only the newest counts: how one goes over into the next is of no weight here.
    let moment = body.clips.main();
    let mut nearest: Option<(f32, Hit)> = None;
    for node in (top..model.nodes.len()).filter(|node| is_below(model, *node, top)) {
        let Some(mesh) = model.nodes[node].mesh() else { continue };
        let space = body.space() * rig.place(node, moment);
        let inside = space.inverse();
        let [from_here, to_here] = [from, to].map(|point| inside.transform_point3(point));
        if !passes(mesh.min, mesh.max, from_here, to_here) {
            continue;
        }
        let Some((way, normal)) = pierce(mesh, from_here, to_here) else { continue };
        if nearest.as_ref().is_none_or(|(least, _)| way < *least) {
            let normal = space.transform_vector3(normal).normalize_or_zero();
            nearest = Some((way, Hit { point: from.lerp(to, way), normal, part: model.nodes[node].name.clone() }));
        }
    }
    nearest.map(|(_, hit)| hit)
}

/// Whether a path goes through a box or ends in it (K1 0x004aa610).
fn passes(min: Vec3, max: Vec3, from: Vec3, to: Vec3) -> bool {
    let way = to - from;
    let (mut first, mut last) = (0.0_f32, 1.0_f32);
    for axis in 0..3 {
        if way[axis] == 0.0 {
            if from[axis] < min[axis] || from[axis] > max[axis] {
                return false;
            }
            continue;
        }
        let ends = [min[axis], max[axis]].map(|side| (side - from[axis]) / way[axis]);
        first = first.max(ends[0].min(ends[1]));
        last = last.min(ends[0].max(ends[1]));
    }
    first <= last
}

/// The node of an obstacle that swoops run into.
pub(super) const BUMP: &str = "hitbump";

/// The corners of the box around a node of a model at rest and what hangs below it. Both are the origin when there is nothing
/// to hit.
pub(super) fn bounds(rig: &Rig, node: &str) -> [Vec3; 2] {
    let model = rig.model();
    let Some(top) = model.find_node(node) else { return [Vec3::ZERO; 2] };
    let nodes = (top..model.nodes.len()).filter(|node| is_below(model, *node, top));
    let corners = nodes
        .filter_map(|node| Some((model.nodes[node].mesh()?, rig.place(node, None))))
        .flat_map(|(mesh, space)| mesh.positions.iter().map(move |corner| space.transform_point3(*corner)));
    let box_around = corners.fold(None, |found: Option<[Vec3; 2]>, corner| {
        let [min, max] = found.unwrap_or([corner; 2]);
        Some([min.min(corner), max.max(corner)])
    });
    box_around.unwrap_or_default()
}

fn is_below(model: &Model, node: usize, top: usize) -> bool {
    std::iter::successors(Some(node), |node| model.nodes[*node].parent).any(|node| node == top)
}

/// How far along a path the first face is that it goes through from the front, from 0 to 1, and the normal of that face
/// (K1 0x004ab750). A path that comes from behind goes through, so whoever is inside of a closed box gets out of it.
fn pierce(mesh: &Mesh, from: Vec3, to: Vec3) -> Option<(f32, Vec3)> {
    /// How far outside of an edge still counts (K1 0x007440f8).
    const EDGE: f32 = -1e-5;
    let through = |(corners, face): (&[u16; 3], &ke_formats::model::Face)| {
        let front = face.normal.dot(from) + face.distance;
        let back = face.normal.dot(to) + face.distance;
        if !(front >= 0.0 && back <= 0.0 && front != back) {
            return None;
        }
        let way = front / (front - back);
        let point = from.lerp(to, way);
        let [a, b, c] = corners.map(|corner| mesh.positions.get(usize::from(corner)).copied());
        let corners = [a?, b?, c?];
        let is_inside = (0..3).all(|corner| {
            let edge = corners[(corner + 1) % 3] - corners[corner];
            edge.cross(point - corners[corner]).dot(face.normal) >= EDGE
        });
        is_inside.then_some((way, face.normal))
    };
    let hits = mesh.triangles.iter().zip(&mesh.faces).filter_map(through);
    hits.min_by(|(way, _), (other, _)| way.total_cmp(other))
}

/// Whether two that move come closer to each other than `reach` (K1 0x0066eda0, 0x004abdd0). Each is given by where it was
/// and where it is.
///
/// Two that move side by side at the same speed never touch, however near they are. That is how the original has it.
pub(super) fn touch(one: [Vec3; 2], other: [Vec3; 2], reach: f32) -> bool {
    let (before, now) = (one[0] - other[0], one[1] - other[1]);
    let way = now - before;
    let length = way.length_squared();
    if length < 1e-9 {
        return false;
    }
    let nearest = before + way * (-before.dot(way) / length).clamp(0.0, 1.0);
    nearest.length() < reach
}

/// Whether the paths of two come closer to each other than `reach` at any place, even at different times
/// (K2 0x008369f0, 0x00517e00). What counts as the distance is the longest side of the box around the shortest way between
/// both.
pub(super) fn cross(one: [Vec3; 2], other: [Vec3; 2], reach: f32) -> bool {
    let (from, to) = nearest_points(one, other);
    (from - to).abs().max_element() < reach
}

/// The points at which two straight paths are nearest to each other.
pub(super) fn nearest_points([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> (Vec3, Vec3) {
    let (one, other, between) = (b - a, d - c, a - c);
    let (long, wide) = (one.length_squared(), other.length_squared());
    let (along, across) = (one.dot(between), other.dot(between));
    let slant = one.dot(other);
    let share = |over: f32, under: f32| if under > 0.0 { (over / under).clamp(0.0, 1.0) } else { 0.0 };
    // The best place on the first path, then that on the second one for it, then again on the first one.
    let first = share(slant * across - along * wide, long * wide - slant * slant);
    let second = share(slant * first + across, wide);
    let first = share(slant * second - along, long);
    (a + one * first, c + other * second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Vec3 {
        Vec3::new(x, y, 0.0)
    }

    #[test]
    fn a_path_goes_through_a_box_or_past_it() {
        let meets = |from, to| passes(Vec3::splat(-1.0), Vec3::ONE, from, to);
        assert!(meets(at(-5.0, 0.0), at(5.0, 0.0)) && meets(at(-5.0, 0.5), at(0.0, 0.0)), "through, and into it");
        assert!(meets(at(0.0, 0.0), at(0.5, 0.0)) && meets(at(0.0, 0.0), at(9.0, 9.0)), "inside, and out of it");
        assert!(!meets(at(-5.0, 0.0), at(-2.0, 0.0)), "it ends before");
        assert!(!meets(at(-5.0, 2.0), at(5.0, 2.0)) && !meets(at(-3.0, 0.0), at(0.0, 3.0)), "beside it");
    }

    #[test]
    fn two_touch_when_their_ways_come_close_at_the_same_time() {
        let pad = [at(0.0, 10.0); 2];
        assert!(touch([at(2.0, 0.0), at(2.0, 20.0)], pad, 3.0));
        assert!(!touch([at(4.0, 0.0), at(4.0, 20.0)], pad, 3.0));
        assert!(!touch([at(0.0, 0.0), at(0.0, 5.0)], pad, 3.0), "it isn't there yet");
        assert!(!touch(pad, pad, 3.0), "nobody moves");
        // Both pass the same place, but one after the other.
        let (early, late) = ([at(-9.0, 0.0), at(9.0, 0.0)], [at(0.0, -30.0), at(0.0, 0.0)]);
        assert!(!touch(early, late, 3.0) && cross(early, late, 3.0));
    }

    #[test]
    fn the_distance_of_paths_is_the_longest_side_of_a_box() {
        let still = [at(0.0, 0.0); 2];
        let corner = [Vec3::new(2.0, 2.0, 2.0); 2];
        assert!(cross(still, corner, 2.1) && !cross(still, corner, 2.0));
        let (across, along) = ([at(-5.0, 3.0), at(5.0, 3.0)], [at(1.0, -5.0), at(1.0, 0.0)]);
        assert!(cross(across, along, 3.1) && !cross(across, along, 3.0));
    }
}
