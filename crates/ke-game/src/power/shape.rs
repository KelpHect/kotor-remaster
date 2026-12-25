//! The objects inside a shape, for scripts that go through all of them.

use ke_frame::ObjectId;
use ke_math::Vec3;

use crate::object::{Object, ObjectType};
use crate::world::World;

/// A piece of space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    kind: Kind,
    /// How large it is, in metres.
    size: f32,
    /// Where it is, or where it leads to.
    to: Vec3,
    /// Where it starts.
    from: Vec3,
}

/// The kinds of shapes, in the order of their numbers in scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Around a line from the object that runs the script, as long as the size.
    Cylinder,
    /// From a point towards the place.
    Cone,
    /// Around the place. The size is half an edge.
    Cube,
    /// From the object that runs the script towards the place, 30 degrees to each side.
    ForceCone,
    /// Around the place.
    Ball,
}

/// How far from its line a cylinder reaches, in metres.
const CYLINDER: f32 = 1.5;

impl Shape {
    /// The shape that a script asks for (K1 0x0054a260). Cylinders and the cones of powers start at the caller, the other
    /// cones at `origin`.
    pub fn new(number: i32, size: f32, to: Vec3, origin: Vec3, caller: Option<Vec3>) -> Self {
        let kind = match number {
            0 => Kind::Cylinder,
            1 => Kind::Cone,
            2 => Kind::Cube,
            3 => Kind::ForceCone,
            _ => Kind::Ball,
        };
        let from = if matches!(kind, Kind::Cylinder | Kind::ForceCone) { caller.unwrap_or(origin) } else { origin };
        if kind != Kind::Cylinder {
            return Self { kind, size, to, from };
        }
        let direction = (to - from).normalize_or_zero();
        let direction = if direction.length_squared() <= 0.0001 { Vec3::Y } else { direction };
        Self { kind, size, to: from + direction * size, from }
    }

    /// Between which x something inside lies.
    fn range(&self) -> (f32, f32) {
        let Self { from, to, size, .. } = *self;
        match self.kind {
            Kind::Cone | Kind::ForceCone => (from.x.min(to.x) - size, from.x.max(to.x) + size),
            Kind::Cube | Kind::Ball => (to.x - size, to.x + size),
            Kind::Cylinder => {
                let side = ((to - from).normalize_or_zero().y * CYLINDER).abs();
                (from.x.min(to.x) - side, from.x.max(to.x) + side)
            }
        }
    }

    fn contains(&self, point: Vec3) -> bool {
        let Self { from, to, size, .. } = *self;
        let (line, way) = (to - from, point - from);
        let along = || {
            let length = line.length_squared();
            if length == 0.0 { from } else { from + line * (way.dot(line) / length) }
        };
        let cosine = || line.normalize_or_zero().dot(way.normalize_or_zero());
        match self.kind {
            Kind::Cylinder => {
                let is_ahead = way.length_squared() <= size * size && cosine() >= 0.0;
                is_ahead && point.distance_squared(along()) <= CYLINDER * CYLINDER
            }
            Kind::Cone => {
                // The original takes the distance of the nearest point on the axis from the corner of the area, instead of
                // that from the tip of the cone.
                let width = along().length() * (size / line.length());
                cosine() > 0.0 && point.distance_squared(along()) <= width * width
            }
            Kind::Cube => {
                let away = (point - to).abs();
                away.x <= size && away.y <= size && away.z <= size
            }
            Kind::ForceCone => cosine() >= 0.866 && along().distance_squared(from) <= size * size,
            Kind::Ball => point.distance_squared(to) <= size * size,
        }
    }

    /// The first object of these types inside, from the `start`th of the area on, which counts them from west to east. Gives
    /// back its place, too, so that the search can go on behind it.
    pub fn next(&self, world: &World, types: i32, start: Option<usize>) -> Option<(usize, ObjectId)> {
        let placed = world.objects.placed();
        let place = |id: &ObjectId| world.objects.get(*id).map(Object::position);
        let (west, east) = self.range();
        let start = start.unwrap_or_else(|| placed.partition_point(|id| place(id).is_some_and(|place| place.x < west)));
        let is_wanted = |kind: ObjectType| types & 0x7FFF == 0x7FFF || types & kind.bit() != 0;
        (start..)
            .zip(placed.get(start..)?)
            .map_while(|(at, id)| Some((at, world.objects.get(*id)?)))
            .take_while(|(_, object)| object.position().x <= east)
            .find(|(_, object)| is_wanted(object.object_type()) && self.contains(object.position()))
            .map(|(at, object)| (at, object.id()))
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_6;

    use super::*;

    const TO: Vec3 = Vec3::new(10.0, 0.0, 0.0);

    /// The points along a row that lie in a shape of this kind and size. It starts at the origin.
    fn inside(number: i32, size: f32, y: f32) -> Vec<i32> {
        let shape = Shape::new(number, size, TO, Vec3::ZERO, None);
        (-20..=20).filter(|x| shape.contains(Vec3::new(*x as f32, y, 0.0))).collect()
    }

    #[test]
    fn balls_and_cubes_lie_around_the_place() {
        assert_eq!(inside(4, 2.0, 0.0), [8, 9, 10, 11, 12]);
        assert_eq!(inside(4, 2.0, 1.9), [10]);
        assert_eq!(inside(2, 2.0, 1.9), [8, 9, 10, 11, 12]);
    }

    #[test]
    fn a_cylinder_is_as_long_as_its_size_and_three_metres_thick() {
        assert_eq!(inside(0, 5.0, 1.5), [0, 1, 2, 3, 4]);
        assert_eq!(inside(0, 5.0, 1.6), []);
        let nowhere = Shape::new(0, 5.0, Vec3::ZERO, Vec3::ZERO, None);
        assert_eq!(nowhere.to, Vec3::new(0.0, 5.0, 0.0), "without a direction it goes north");
    }

    #[test]
    fn a_cone_of_a_power_opens_by_thirty_degrees_to_each_side() {
        assert_eq!(inside(3, 6.0, 1.0), [2, 3, 4, 5, 6]);
        assert_eq!(inside(3, 6.0, 3.0), [6], "it is at least 5.2 metres to where it is 3 metres wide");
    }

    #[test]
    fn another_cone_is_as_wide_at_its_end_as_its_size() {
        assert_eq!(inside(1, 5.0, 2.0), (4..=20).collect::<Vec<_>>(), "it has no end");
    }

    #[test]
    fn the_search_range_holds_every_shape() {
        for number in 0..=4 {
            for angle in 0..12 {
                let (sin, cos) = ke_math::real::sin_cos(f64::from(angle) * FRAC_PI_6);
                let to = Vec3::new(3.0 + 8.0 * cos as f32, 1.0 + 8.0 * sin as f32, 0.0);
                let from = Vec3::new(3.0, 1.0, 0.0);
                let shape = Shape::new(number, 4.0, to, from, None);
                let (west, east) = shape.range();
                let points =
                    (-40..=40).flat_map(|x| (-40..=40).map(move |y| Vec3::new(x as f32 / 2.0, y as f32 / 2.0, 0.0)));
                // The cone of scripts has no end, but nothing farther away is ever looked at.
                let mut inside = points.filter(|point| shape.contains(*point) && point.distance(from) <= 8.0);
                assert!(inside.all(|point| (west..=east).contains(&point.x)), "shape {number} at {angle}");
            }
        }
    }
}
