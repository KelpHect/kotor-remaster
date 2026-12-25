use ke_math::Vec3;

use crate::{Bounds, Meshlet};

/// A mesh cut into meshlets.
#[derive(Debug, Default)]
pub(super) struct Cut {
    pub(super) meshlets: Vec<Meshlet>,
    /// For every vertex of every meshlet, its number in the mesh.
    pub(super) vertices: Vec<u16>,
    /// Three vertices each, counted from the first of their meshlet.
    pub(super) triangles: Vec<[u8; 3]>,
}

/// Fills one meshlet after the other with the triangles in their order.
///
/// The order must stay: the original draws nearly every surface with blending, and where one lets light through, the triangle
/// drawn first is seen through the one drawn later. It costs little. In both games a cut that is free to pick its triangles
/// needs 2.5 per cent fewer meshlets for rigid meshes, because their exporter wrote neighbours one after the other. For
/// skins it would be a third fewer.
pub(super) fn cut(triangles: &[[u16; 3]], positions: &[Vec3]) -> Cut {
    let mut cut = Cut::default();
    cut.triangles.reserve(triangles.len());
    // For every vertex the meshlet that has it, counted from 1, and its number there.
    let mut places = vec![(0_u32, 0_u8); positions.len()];
    let mut start = 0;
    let mut open = Open::default();
    for (index, triangle) in triangles.iter().enumerate() {
        let number = cut.meshlets.len() as u32 + 1;
        let is_new = |corner: usize| {
            let vertex = triangle[corner];
            places[usize::from(vertex)].0 != number && !triangle[..corner].contains(&vertex)
        };
        let new = (0..3).filter(|corner| is_new(*corner)).count();
        if open.vertices + new > Meshlet::MOST_VERTICES || index - start == Meshlet::MOST_TRIANGLES {
            open.close(&mut cut, &triangles[start..index], positions);
            start = index;
        }
        let number = cut.meshlets.len() as u32 + 1;
        cut.triangles.push(triangle.map(|vertex| {
            let place = &mut places[usize::from(vertex)];
            if place.0 != number {
                *place = (number, open.vertices as u8);
                open.vertices += 1;
                cut.vertices.push(vertex);
            }
            place.1
        }));
    }
    if start < triangles.len() {
        open.close(&mut cut, &triangles[start..], positions);
    }
    cut
}

/// The meshlet that is being filled.
#[derive(Default)]
struct Open {
    vertices: usize,
}

impl Open {
    fn close(&mut self, cut: &mut Cut, triangles: &[[u16; 3]], positions: &[Vec3]) {
        let first_vertex = cut.vertices.len() - self.vertices;
        let first_triangle = cut.meshlets.last().map_or(0, |last| last.first_triangle + u32::from(last.triangles));
        let points = cut.vertices[first_vertex..].iter().map(|vertex| positions[usize::from(*vertex)]);
        let bounds = Bounds::around(points);
        cut.meshlets.push(Meshlet {
            center: bounds.center(),
            radius: bounds.radius,
            cone: cone(triangles, positions),
            first_vertex: first_vertex as u32,
            first_triangle,
            vertices: self.vertices as u8,
            triangles: triangles.len() as u8,
        });
        self.vertices = 0;
    }
}

/// The mean direction the triangles face, and the sine of the largest angle between it and one of them, in 8 bits each.
fn cone(triangles: &[[u16; 3]], positions: &[Vec3]) -> [i8; 4] {
    const NEVER: [i8; 4] = [0, 0, 0, 127];
    let facing = |triangle: &[u16; 3]| {
        let [a, b, c] = triangle.map(|vertex| positions[usize::from(vertex)]);
        // A triangle without an area isn't drawn, so it doesn't matter where it faces.
        (b - a).cross(c - a).try_normalize()
    };
    let sum: Vec3 = triangles.iter().filter_map(facing).sum();
    let Some(axis) = sum.try_normalize() else { return NEVER };
    let least = triangles.iter().filter_map(facing).map(|normal| normal.dot(axis)).fold(1.0, f32::min);
    // Wider cones hide a meshlet so rarely that the test isn't worth it.
    if least <= 0.1 {
        return NEVER;
    }
    let axis = axis.to_array();
    let packed = axis.map(|part| (part * 127.0).round() as i8);
    let error: f32 = packed.iter().zip(axis).map(|(packed, exact)| (f32::from(*packed) / 127.0 - exact).abs()).sum();
    let limit = ((1.0 - least * least).max(0.0).sqrt() + error) * 127.0 + 1.0;
    [packed[0], packed[1], packed[2], limit.min(127.0) as i8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of squares, two triangles each, that rises to a ridge in the middle.
    fn sheet(width: u16, height: u16) -> (Vec<[u16; 3]>, Vec<Vec3>) {
        let positions = (0..=height)
            .flat_map(|y| (0..=width).map(move |x| Vec3::new(x.into(), y.into(), f32::from(x.min(width - x)) * 0.5)));
        let square = move |x: u16, y: u16| {
            let corner = y * (width + 1) + x;
            let above = corner + width + 1;
            [[corner, corner + 1, above + 1], [corner, above + 1, above]]
        };
        let triangles = (0..height).flat_map(|y| (0..width).flat_map(move |x| square(x, y)));
        (triangles.collect(), positions.collect())
    }

    #[test]
    fn keeps_every_triangle_in_its_place() {
        let (triangles, positions) = sheet(20, 20);
        let cut = cut(&triangles, &positions);
        let mut drawn = Vec::new();
        for meshlet in &cut.meshlets {
            assert!(usize::from(meshlet.vertices) <= Meshlet::MOST_VERTICES);
            assert!(usize::from(meshlet.triangles) <= Meshlet::MOST_TRIANGLES);
            let vertices = &cut.vertices[meshlet.first_vertex as usize..][..usize::from(meshlet.vertices)];
            let own = &cut.triangles[meshlet.first_triangle as usize..][..usize::from(meshlet.triangles)];
            drawn.extend(own.iter().map(|triangle| triangle.map(|vertex| vertices[usize::from(vertex)])));
            for vertex in vertices {
                let distance = positions[usize::from(*vertex)].distance(meshlet.center);
                assert!(distance <= meshlet.radius * 1.000_001, "{distance} from the middle of {meshlet:?}");
            }
        }
        assert_eq!(drawn, triangles);
        assert_eq!(cut.meshlets.len(), 10, "each has two rows of squares, 63 vertices");
    }

    #[test]
    fn a_meshlet_ends_when_it_is_full() {
        // Triangles around a hub share so many vertices that their own number is the limit.
        let fan: Vec<[u16; 3]> = (0..200).map(|i| [0, 1 + i % 50, 1 + (i + 1) % 50]).collect();
        let positions: Vec<Vec3> = (0..51_u8).map(|i| Vec3::new(f32::from(i).cos(), f32::from(i).sin(), 0.0)).collect();
        let sizes = |cut: &Cut| -> Vec<_> {
            cut.meshlets.iter().map(|meshlet| (meshlet.vertices, meshlet.triangles)).collect()
        };
        assert_eq!(sizes(&cut(&fan, &positions)), [(51, 126), (51, 74)]);
        // Triangles that share nothing fill 63 vertices.
        let apart: Vec<[u16; 3]> = (0..30).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
        let positions: Vec<Vec3> = (0..90_u8).map(|i| Vec3::splat(i.into())).collect();
        assert_eq!(sizes(&cut(&apart, &positions)), [(63, 21), (27, 9)]);
        assert!(cut(&[], &[]).meshlets.is_empty());
    }

    #[test]
    fn a_cone_hides_only_what_faces_away() {
        let (triangles, positions) = sheet(8, 3);
        let [axis_x, _, axis_z, limit] = cone(&triangles, &positions);
        assert!(axis_x == 0 && axis_z == 127 && (56..60).contains(&limit), "both sides rise by a half: {limit}");
        let faces_away = |cone: [i8; 4], eye: Vec3, center: Vec3, radius: f32| {
            let [x, y, z, limit] = cone.map(|part| f32::from(part) / 127.0);
            let way = center - eye;
            way.dot(Vec3::new(x, y, z)) >= limit * way.length() + radius
        };
        let bounds = Bounds::around(positions.iter().copied());
        let hidden = |eye| faces_away(cone(&triangles, &positions), eye, bounds.center(), bounds.radius);
        for i in 0..2000 {
            let z = 1.0 - (2 * i + 1) as f32 / 2000.0;
            let angle = i as f32 * 2.399_963;
            let eye = bounds.center()
                + (Vec3::new(angle.cos(), angle.sin(), 0.0) * (1.0 - z * z).sqrt() + Vec3::Z * z) * 30.0;
            let is_seen = triangles.iter().any(|triangle| {
                let [a, b, c] = triangle.map(|vertex| positions[usize::from(vertex)]);
                (b - a).cross(c - a).dot(eye - a) > 0.0
            });
            assert!(!(hidden(eye) && is_seen), "from {eye:?}");
        }
        assert!(hidden(bounds.center() - Vec3::Z * 30.0), "from right below");
        let all_around = [[0, 1, 2], [0, 2, 1]];
        assert_eq!(cone(&all_around, &[Vec3::ZERO, Vec3::X, Vec3::Y])[3], 127, "two sides hide nothing");
    }
}
