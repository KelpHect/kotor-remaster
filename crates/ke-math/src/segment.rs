use crate::Vec3;

/// A straight line from one point to another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Segment {
    /// Where it begins.
    pub from: Vec3,
    /// Where it ends.
    pub to: Vec3,
}

impl Segment {
    /// The point at a share of its way, from 0 to 1.
    pub fn at(&self, share: f32) -> Vec3 {
        self.from.lerp(self.to, share)
    }

    /// How near it comes to a point.
    pub fn distance(&self, point: Vec3) -> f32 {
        let way = self.to - self.from;
        let share = (point - self.from).dot(way) / way.length_squared();
        // Without any length there is no share.
        point.distance(if share > 0.0 { self.at(share.min(1.0)) } else { self.from })
    }

    /// The share of its way at which it meets the front of a triangle, whose corners go counter-clockwise when seen from
    /// there. The back doesn't stop it (K1 0x004ab750).
    pub fn meets(&self, [a, b, c]: [Vec3; 3]) -> Option<f32> {
        let normal = (b - a).cross(c - a);
        let towards = normal.dot(self.from - self.to);
        let share = (self.from - a).dot(normal) / towards;
        let point = self.at(share);
        let is_inside = |a: Vec3, b: Vec3| (b - a).cross(point - a).dot(normal) >= 0.0;
        let is_met = towards > 0.0 && (0.0..=1.0).contains(&share);
        (is_met && is_inside(a, b) && is_inside(b, c) && is_inside(c, a)).then_some(share)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: [Vec3; 3] = [Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];

    fn line(from: [f32; 3], to: [f32; 3]) -> Segment {
        Segment { from: from.into(), to: to.into() }
    }

    #[test]
    fn the_front_of_a_triangle_stops_it() {
        assert_eq!(line([0.5, 0.5, 3.0], [0.5, 0.5, -1.0]).meets(TRIANGLE), Some(0.75));
        assert_eq!(line([1.5, 1.5, 3.0], [1.5, 1.5, -1.0]).meets(TRIANGLE), None, "beside it");
        assert_eq!(line([0.5, 0.5, -1.0], [0.5, 0.5, 3.0]).meets(TRIANGLE), None, "from behind");
        assert_eq!(line([0.5, 0.5, 3.0], [0.5, 0.5, 1.0]).meets(TRIANGLE), None, "it ends before");
        assert_eq!(line([0.5, 0.5, 3.0], [1.5, 0.5, 3.0]).meets(TRIANGLE), None, "along it");
        assert_eq!(line([0.5, 0.5, 3.0], [0.5, 0.5, 3.0]).meets(TRIANGLE), None, "no way at all");
    }

    #[test]
    fn a_point_is_nearest_to_an_end_or_to_the_middle() {
        let line = line([0.0, 0.0, 3.0], [0.0, 0.0, 1.0]);
        for (point, distance) in [([4.0, 0.0, 2.0], 4.0), ([0.0, 0.0, 0.0], 1.0), ([0.0, 3.0, 7.0], 5.0)] {
            assert_eq!(line.distance(point.into()), distance, "{point:?}");
        }
        assert_eq!(Segment::default().distance(Vec3::X), 1.0);
    }
}
