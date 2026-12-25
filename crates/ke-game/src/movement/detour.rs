//! The way around a creature that has come into the way (K1 0x005d0840).

use ke_frame::ObjectId;
use ke_math::Vec2;
use ke_reflect::Reflect;

use super::sweep::crossing;
use super::terrain::{Neighbour, Terrain, Walker, Way};

/// How somebody goes around a creature, seen from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub(super) enum Turn {
    /// With the creature on the right.
    #[default]
    Clockwise,
    /// With the creature on the left.
    Counterclockwise,
}

/// What becomes of a way that a creature stands on.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Detour {
    /// It leads around the creature now.
    Around {
        /// The whole way.
        points: Vec<Vec2>,
        /// The number of the point to go to next.
        next: usize,
        /// The creature that stands on the new part, when it isn't free either.
        meets: Option<ObjectId>,
    },
    /// It ends right beside the creature, which is near enough.
    Arrived,
    /// It doesn't lead past the creature.
    Elsewhere,
    /// Something else is in the way on both sides.
    Blocked,
}

/// A hexagon around a creature. Its corners go around it clockwise.
struct Hexagon {
    corners: [Vec2; 6],
}

/// Where a way meets a hexagon.
#[derive(Clone, Copy, Debug)]
struct Crossing {
    /// The number of the point to which this part of the way leads.
    leg: usize,
    /// The side of the hexagon, by the corner at which it begins.
    side: usize,
    place: Vec2,
}

/// Looks for a way around `blocker` for somebody who is going to the point `next` of a way, facing in a direction of
/// length 1. It tries the turn `first` before the other, and takes that only when it is better.
pub(super) fn around(
    terrain: &Terrain<'_>,
    walker: &Walker,
    facing: Vec2,
    blocker: &Neighbour,
    (points, next): (&[Vec2], usize),
    first: Turn,
) -> Detour {
    /// How much farther the way leads around the creature than the two bodies need (K1 0x007a2274).
    const MARGIN: f32 = 0.2;
    let middle = blocker.position.truncate();
    let hexagon = Hexagon::new(middle, facing, blocker.body.space + walker.body.space + MARGIN);
    if points.last().is_some_and(|end| hexagon.contains(*end)) {
        return Detour::Arrived;
    }
    // Every part of the way counts once, with the first side of the hexagon that it crosses, even when it goes in and out
    // again. So one long part leads around a creature on its left, but not around one on its right.
    let mut crossings = (1..points.len()).filter_map(|leg| hexagon.crossing(leg, points[leg - 1], points[leg])).rev();
    let Some(exit) = crossings.next() else { return Detour::Elsewhere };
    let entry = crossings.next().unwrap_or_else(|| {
        let leg = next.saturating_sub(1);
        // The original measures from a point at height 0 to the corners on the floor.
        let height = |side: usize| if side == 0 { blocker.position.z } else { terrain.height(hexagon.corners[side]) };
        let distance = |side: &usize| {
            let corner = hexagon.corners[*side].extend(height(*side));
            corner.distance_squared(points[leg].extend(0.0))
        };
        let side = (0..6).min_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap_or(0);
        Crossing { leg, side, place: hexagon.corners[side] }
    });
    let ways = [first, first.other()].map(|turn| {
        let way = hexagon.way(entry, exit, turn);
        let obstacle = way.windows(2).find_map(|leg| match terrain.way(walker, leg[0], leg[1], walker.body.radius) {
            Way::Clear => None,
            Way::Creature(id) => Some(Some(id)),
            _ => Some(None),
        });
        (way, obstacle)
    });
    let score = |obstacle: &Option<Option<ObjectId>>| match obstacle {
        None => 2,
        Some(Some(_)) => 1,
        Some(None) => 0,
    };
    let [one, other] = ways;
    let (way, obstacle) = if score(&other.1) > score(&one.1) { other } else { one };
    if score(&obstacle) == 0 {
        return Detour::Blocked;
    }
    // When it goes in and out on one part, the end of this part is lost with the rest of it.
    let rest = if entry.leg == exit.leg { exit.leg + 1 } else { exit.leg };
    let points = [&points[..entry.leg], &way, points.get(rest..).unwrap_or_default()].concat();
    Detour::Around { points, next: next.min(entry.leg), meets: obstacle.flatten() }
}

impl Turn {
    pub fn other(self) -> Self {
        match self {
            Self::Clockwise => Self::Counterclockwise,
            Self::Counterclockwise => Self::Clockwise,
        }
    }
}

impl Hexagon {
    /// A hexagon with a circle of the radius `inner` in it. One corner looks against `facing` (K1 0x005cf1f0).
    fn new(middle: Vec2, facing: Vec2, inner: f32) -> Self {
        const COS_30: f32 = 0.866_025;
        let mut corner = -facing * (inner / COS_30);
        let corners = [(); 6].map(|()| {
            let place = middle + corner;
            corner = corner * 0.5 - corner.perp() * 0.866_025_4;
            place
        });
        Self { corners }
    }

    fn sides(&self) -> impl Iterator<Item = (Vec2, Vec2)> {
        (0..6).map(|side| (self.corners[side], self.corners[(side + 1) % 6]))
    }

    /// Whether a point is in it or on its edge (K1 0x005cfc70).
    fn contains(&self, point: Vec2) -> bool {
        self.sides().all(|(start, end)| (end - start).perp_dot(point - start) <= 0.0)
    }

    /// The first side that a part of a way crosses (K1 0x005d0160).
    fn crossing(&self, leg: usize, from: Vec2, to: Vec2) -> Option<Crossing> {
        let mut places = self.sides().map(|(start, end)| crossing(from, to, start, end)).enumerate();
        places.find_map(|(side, place)| Some(Crossing { leg, side, place: place? }))
    }

    /// The way from one crossing to another along the corners between them (K1 0x005cf7a0, 0x005cf650).
    fn way(&self, entry: Crossing, exit: Crossing, turn: Turn) -> Vec<Vec2> {
        let steps = match turn {
            _ if entry.side == exit.side => 0,
            Turn::Clockwise => (exit.side + 6 - entry.side) % 6,
            Turn::Counterclockwise => (entry.side + 6 - exit.side) % 6,
        };
        let corner = |step: usize| match turn {
            Turn::Clockwise => self.corners[(entry.side + 1 + step) % 6],
            Turn::Counterclockwise => self.corners[(entry.side + 6 - step) % 6],
        };
        let corners = (0..steps).map(corner);
        std::iter::once(entry.place).chain(corners).chain([exit.place]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Around the zero point, for somebody who walks along the x axis. The corners are 1 m away.
    fn hexagon() -> Hexagon {
        Hexagon::new(Vec2::ZERO, Vec2::X, 0.866_025)
    }

    /// Points in tenths of a metre.
    fn tenths(points: &[Vec2]) -> Vec<[i32; 2]> {
        points.iter().map(|point| [point.x, point.y].map(|value| (value * 10.0).round() as i32)).collect()
    }

    #[test]
    fn the_first_corner_looks_at_the_walker_and_the_others_follow_clockwise() {
        assert_eq!(tenths(&hexagon().corners), [[-10, 0], [-5, 9], [5, 9], [10, 0], [5, -9], [-5, -9]]);
        assert!(hexagon().contains(Vec2::new(0.9, 0.0)) && !hexagon().contains(Vec2::new(0.9, 0.3)));
    }

    #[test]
    fn a_way_goes_over_the_corners_between_its_ends() {
        let at = |side, x, y| Crossing { leg: 1, side, place: Vec2::new(x, y) };
        let (entry, exit) = (at(5, -0.9, -0.1), at(3, 0.9, -0.1));
        let way = |turn| tenths(&hexagon().way(entry, exit, turn));
        assert_eq!(way(Turn::Clockwise), [[-9, -1], [-10, 0], [-5, 9], [5, 9], [10, 0], [9, -1]]);
        assert_eq!(way(Turn::Counterclockwise), [[-9, -1], [-5, -9], [5, -9], [9, -1]]);
        assert_eq!(hexagon().way(entry, entry, Turn::Clockwise).len(), 2, "in and out through the same side");
    }

    #[test]
    fn a_part_of_a_way_counts_with_the_first_side_it_crosses() {
        let side = |y: f32| hexagon().crossing(1, Vec2::new(-5.0, y), Vec2::new(5.0, y)).map(|crossing| crossing.side);
        assert_eq!([side(0.2), side(-0.2), side(2.0)], [Some(0), Some(3), None]);
    }
}
