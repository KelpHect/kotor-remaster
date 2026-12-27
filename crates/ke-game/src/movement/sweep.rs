//! A body on a straight way, and the walls that stop it.

use ke_math::{Vec2, Vec3};

use super::faces::{Face, Faces};

/// The ground that a body covers on a straight way: a strip as wide as the body with a round end. There is no round
/// beginning, so that a body gets away from a wall that it touches already (K1 0x005972b0).
#[derive(Clone, Copy, Debug)]
pub(super) struct Sweep {
    from: Vec2,
    to: Vec3,
    /// Of length 1.
    direction: Vec2,
    length: f32,
    radius: f32,
    /// The heights between which something stops the body.
    pub low: f32,
    pub high: f32,
    min: Vec2,
    max: Vec2,
}

/// How something stops a body, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Contact {
    /// Along a wall. The middle of the body gets to `place` on its way, and nowhere beyond that against `normal`, which has
    /// the length 1.
    Wall { place: Vec2, normal: Vec2 },
    /// With a corner, which is here.
    Corner(Vec2),
    /// The body starts in the middle of it.
    Inside,
}

impl Sweep {
    /// A body of this radius on its way. Without a way it meets nothing.
    pub fn new(from: Vec2, to: Vec3, radius: f32, low: f32, high: f32) -> Option<Self> {
        let way = to.truncate() - from;
        let direction = way.try_normalize()?;
        let side = direction.perp().abs() * radius;
        // A centimetre more, and as much as the round end needs.
        let (margin, end) = (Vec2::splat(0.01), to.truncate() + direction * radius);
        let (min, max) = (from.min(end) - side - margin, from.max(end) + side + margin);
        Some(Self { from, to, direction, length: way.length(), radius, low, high, min, max })
    }

    /// Whether something in a box can stop it.
    fn is_near(&self, min: Vec3, max: Vec3) -> bool {
        let overlaps = min.x <= self.max.x
            && max.x >= self.min.x
            && min.y <= self.max.y
            && max.y >= self.min.y
            && min.z <= self.high
            && max.z >= self.low;
        overlaps && {
            let (middle, half) = ((min + max).truncate() * 0.5, (max - min).truncate() * 0.5);
            let side = self.direction.perp();
            let reach = half.dot(side.abs()) + self.radius + 0.01;
            (middle - self.from).dot(side).abs() <= reach
        }
    }

    /// Whether one of these faces stops the body.
    pub fn is_stopped(&self, faces: &Faces) -> bool {
        faces.near(|min, max| self.is_near(min, max)).any(|face| self.meets(face))
    }

    /// Where these faces stop the body: the contact that comes first on the way, and how far on the way it is.
    pub fn contact(&self, faces: &Faces) -> Option<(f32, Contact)> {
        let near = faces.near(|min, max| self.is_near(min, max));
        near.filter_map(|face| self.contact_with(face)).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Whether a corner lies on the ground that the body covers.
    fn covers(&self, corner: Vec3) -> bool {
        let from = corner.truncate() - self.from;
        if (0.0..=self.length).contains(&from.dot(self.direction)) {
            self.direction.perp_dot(from).abs() <= self.radius
        } else {
            corner.distance_squared(self.to) <= self.radius * self.radius
        }
    }

    /// Whether a face reaches into the heights that count.
    fn is_level_with(&self, face: &Face) -> bool {
        let heights = face.corners.map(|corner| corner.z);
        heights.iter().any(|height| *height <= self.high) && heights.iter().any(|height| *height >= self.low)
    }

    fn meets(&self, face: &Face) -> bool {
        if !self.is_level_with(face) {
            return false;
        }
        let covered = face.corners.map(|corner| self.covers(corner));
        let stops = |(corner, covered): (Vec3, bool)| covered && (self.low..=self.high).contains(&corner.z);
        if face.corners.into_iter().zip(covered).any(stops) {
            return true;
        }
        // A side whose ends are both covered but too high or too low doesn't stop the body by what lies between them.
        let crosses = |side: usize| {
            let next = (side + 1) % 3;
            let (start, end) = (face.corners[side].truncate(), face.corners[next].truncate());
            !(covered[side] && covered[next])
                && (self.edges().into_iter().any(|(from, to)| crossing(start, end, from, to).is_some())
                    || self.round_end(start, end).next().is_some())
        };
        (0..3).any(crosses) || face.is_under(self.from)
    }

    /// The two long sides of the strip and its beginning.
    fn edges(&self) -> [(Vec2, Vec2); 3] {
        let side = self.direction.perp() * self.radius;
        let (from, to) = (self.from, self.to.truncate());
        [(from + side, to + side), (from - side, to - side), (from - side, from + side)]
    }

    /// Where a line goes through the edge of the round end. It is a millimetre larger than the body.
    fn round_end(&self, start: Vec2, end: Vec2) -> impl Iterator<Item = Vec2> {
        circle_crossings(self.to.truncate(), self.radius + 0.001, start, end)
    }

    fn contact_with(&self, face: &Face) -> Option<(f32, Contact)> {
        if !self.is_level_with(face) {
            return None;
        }
        let along = |point: Vec2| (point - self.from).dot(self.direction);
        let covered = face.corners.map(|corner| self.covers(corner));
        let corners = face.corners.into_iter().zip(covered);
        let corners = corners.filter(|(corner, covered)| *covered && (self.low..=self.high).contains(&corner.z));
        let corners = corners.map(|(corner, _)| (along(corner.truncate()), Contact::Corner(corner.truncate())));
        let sides = (0..3).filter(|side| !(covered[*side] && covered[(side + 1) % 3])).filter_map(|side| {
            let (start, end) = (face.corners[side].truncate(), face.corners[(side + 1) % 3].truncate());
            let crossings = self.edges().into_iter().filter_map(|(from, to)| crossing(start, end, from, to));
            let round = self.round_end(start, end).filter(|point| along(*point) >= 0.0);
            let first = crossings.chain(round).map(along).min_by(f32::total_cmp)?;
            Some((first, self.contact_with_line(start, end)))
        });
        let first = corners.chain(sides).min_by(|a, b| a.0.total_cmp(&b.0));
        if face.is_under(self.from) { Some((f32::NEG_INFINITY, Contact::Inside)) } else { first }
    }

    /// The contact with a wall between two points, with the place on the way of the body. Three centimetres of the way are
    /// left between the two (K1 0x005972b0).
    fn contact_with_line(&self, start: Vec2, end: Vec2) -> Contact {
        let Some(line) = (end - start).try_normalize() else { return Contact::Corner(start) };
        // Towards the side from which the body comes.
        let normal = if line.perp_dot(self.direction) > 0.0 { -line.perp() } else { line.perp() };
        let gap = self.radius + 0.03 * self.direction.dot(normal).abs();
        let approach = self.direction.dot(normal);
        let along = if approach == 0.0 { 0.0 } else { ((start - self.from).dot(normal) + gap) / approach };
        Contact::Wall { place: self.from + self.direction * along, normal }
    }
}

/// The point where two lines cross that end in these points. Ends that touch count, parallel lines never cross
/// (K1 0x004ac340).
pub(super) fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<Vec2> {
    let (first, second) = (b - a, d - c);
    let turn = first.perp_dot(second);
    let along_first = (c - a).perp_dot(second) / turn;
    let along_second = (c - a).perp_dot(first) / turn;
    let is_within = |along: f32| (0.0..=1.0).contains(&along);
    (turn != 0.0 && is_within(along_first) && is_within(along_second)).then(|| a + first * along_first)
}

/// Where a line between two points goes through a circle: at up to two points, the later one first (K1 0x004aab50).
pub(super) fn circle_crossings(middle: Vec2, radius: f32, start: Vec2, end: Vec2) -> impl Iterator<Item = Vec2> {
    let (way, from) = (end - start, start - middle);
    let (a, b, c) = (way.dot(way), 2.0 * from.dot(way), from.dot(from) - radius * radius);
    let under_root = b * b - 4.0 * a * c;
    let root = under_root.max(0.0).sqrt();
    let count = match under_root {
        0.0 => 1,
        under_root if under_root > 0.0 => 2,
        _ => 0,
    };
    [root - b, -root - b]
        .into_iter()
        .take(count)
        .map(move |along| along / (2.0 * a))
        .filter(|along| (0.0..=1.0).contains(along))
        .map(move |along| start + way * along)
}
