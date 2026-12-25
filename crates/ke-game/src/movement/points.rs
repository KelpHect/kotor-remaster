//! The search along the path points of an area (K1 0x004c2200).

use std::rc::Rc;

use ke_formats::Pth;
use ke_math::{Vec2, Vec3};

use super::grid;
use super::terrain::{Crowd, Terrain, Walker, Way};

/// Looks for a way along the path points, from start to goal. It isn't smooth yet.
pub(super) fn find(terrain: &Terrain<'_>, points: &Pth, walker: &Walker, start: Vec3, goal: Vec3) -> Option<Vec<Vec2>> {
    let (from, to) = (start.truncate(), goal.truncate());
    let first = nearest(terrain, points, walker, from)?;
    let last = nearest(terrain, points, walker, to)?;
    let along = if first == last { vec![first] } else { search(terrain, points, walker, (first, last), start, goal)? };
    let mut along: Vec<Vec2> = along.into_iter().map(|point| points.points[point].position).collect();

    // The way to the first point, or to a later one when there is none. Nobody is in the way as long as it goes on from
    // there to other points.
    let way_to = |point: Vec2, is_end: bool| {
        let walker = Walker { is_alone: !is_end, ..*walker };
        let is_clear = |from, to| terrain.is_clear(&walker, from, to);
        let straight = || is_clear(from, point).then(|| vec![from, point]);
        straight().or_else(|| grid::find(&is_clear, from, point, walker.body.radius, 0.0))
    };
    let mut way = loop {
        match way_to(*along.first()?, along.len() == 1) {
            Some(way) => break way,
            None if along.len() > 1 => drop(along.remove(0)),
            None => return None,
        }
    };
    // The same for the way from the last one.
    let way_from = |point: Vec2, is_end: bool| {
        let walker = Walker { is_alone: !is_end, ..*walker };
        let is_clear = |from, to| terrain.is_clear(&walker, from, to);
        let backwards = terrain.way(&walker, to, point, walker.body.radius);
        let straight = matches!(backwards, Way::Clear | Way::Creature(_)).then(|| vec![point, to]);
        straight.or_else(|| grid::find(&is_clear, point, to, walker.body.radius, 0.0))
    };
    let end = loop {
        match way_from(*along.last()?, along.len() == 1) {
            Some(way) => break way,
            None if along.len() > 1 => drop(along.pop()),
            None => return None,
        }
    };
    // Both ways have the point in which they meet the others.
    way.pop();
    way.append(&mut along);
    way.extend(&end[1..]);
    Some(way)
}

/// The nearest path point that lies in a straight way, of those in the smallest square around a place that has any
/// (K1 0x004bd770).
fn nearest(terrain: &Terrain<'_>, points: &Pth, walker: &Walker, from: Vec2) -> Option<usize> {
    // Fifty squares that grow by ten metres. Each time only the new ring counts.
    let ring = |position: Vec2| {
        let distance = (position - from).abs().max_element();
        ((distance / 10.0).ceil() as u32).max(1)
    };
    let mut points: Vec<_> = (0..)
        .zip(&points.points)
        .map(|(number, point)| (ring(point.position), point.position.distance_squared(from), number, point.position))
        .filter(|(ring, ..)| *ring <= 50)
        .collect();
    points.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    let is_in_sight = |position: Vec2| {
        matches!(terrain.way(walker, from, position, walker.body.radius), Way::Clear | Way::Creature(_))
    };
    points.into_iter().find(|(.., position)| is_in_sight(*position)).map(|(_, _, number, _)| number)
}

/// A way from one point to a neighbour.
#[derive(Clone, Copy, Debug)]
struct Edge {
    to: usize,
    length: f32,
}

struct Search<'a> {
    terrain: &'a Terrain<'a>,
    points: &'a Pth,
    walker: &'a Walker,
    last: usize,
    path: Vec<usize>,
    /// How many points the pass has looked at.
    looked_at: u32,
    /// Whether it gave up a point because the way got too long. If not, a longer limit is of no use.
    was_cut_short: bool,
    seen: Seen,
    /// The ways from each point, once somebody asked for them.
    edges: Vec<Option<Rc<[Edge]>>>,
}

/// A pass that has looked at so many points ends the search.
const MOST_POINTS: u32 = 4096;
/// So do this many in all passes together. The original gives up after a hundred updates of the game, and how far it gets in
/// one depends on the computer.
const MOST_IN_ALL: u32 = 50_000;
/// No way of the games comes near this number of points. It keeps the search from using up the stack.
const LONGEST: usize = 1000;

/// The points to pass from one to another. It is a search with a limit on the length that grows from pass to pass, so it is
/// a short way, but not always the shortest (K1 0x004c0b30).
fn search(
    terrain: &Terrain<'_>,
    points: &Pth,
    walker: &Walker,
    (first, last): (usize, usize),
    start: Vec3,
    goal: Vec3,
) -> Option<Vec<usize>> {
    let quarter = goal.distance(start) * 0.25;
    let mut search = Search {
        terrain,
        points,
        walker,
        last,
        path: Vec::new(),
        looked_at: 0,
        was_cut_short: false,
        seen: Seen::default(),
        edges: vec![None; points.points.len()],
    };
    let mut limit = quarter + 10.0;
    let mut in_all = 0;
    while in_all < MOST_IN_ALL {
        limit += quarter;
        (search.looked_at, search.was_cut_short) = (0, false);
        search.path.clear();
        if search.visit(first, 0.0, limit) {
            return Some(search.path);
        }
        if search.looked_at >= MOST_POINTS || !search.was_cut_short || quarter <= 0.0 {
            return None;
        }
        in_all += search.looked_at + 1;
    }
    None
}

impl Search<'_> {
    fn position(&self, point: usize) -> Vec2 {
        self.points.points[point].position
    }

    fn visit(&mut self, point: usize, cost: f32, left: f32) -> bool {
        self.path.push(point);
        if point == self.last {
            return true;
        }
        let position = self.position(point);
        if self.path.len() > LONGEST {
            self.looked_at = MOST_POINTS;
        } else if left < position.distance(self.position(self.last)) {
            self.was_cut_short = true;
        } else if !self.seen.knows_better(position, cost, left) {
            self.looked_at += 1;
            self.seen.remember(position, cost, left);
            for Edge { to, length } in self.edges(point).iter() {
                if self.looked_at >= MOST_POINTS {
                    break;
                }
                if self.visit(*to, cost + length, left - length) {
                    return true;
                }
            }
        }
        self.path.pop();
        false
    }

    /// The neighbours of a point. Nobody moves during a search, so they are the same each time.
    fn edges(&mut self, point: usize) -> Rc<[Edge]> {
        if let Some(edges) = &self.edges[point] {
            return Rc::clone(edges);
        }
        let edges: Rc<[Edge]> = self.edges_from(point).into();
        self.edges[point] = Some(Rc::clone(&edges));
        edges
    }

    /// The neighbours of a point that one can go to, the nearest to the goal first (K1 0x004bdb00).
    fn edges_from(&self, point: usize) -> Vec<Edge> {
        let from = self.position(point);
        let goal = self.position(self.last);
        let mut edges: Vec<(f32, Edge)> = Vec::new();
        for next in &self.points.points[point].leads_to {
            let to = self.position(*next);
            if self.terrain.is_shut(from, to, self.walker.body.radius) {
                continue;
            }
            let length = self.around_somebody(from, to).unwrap_or_else(|| from.distance(to));
            let distance = to.distance(goal);
            // Of two alike the later one comes first.
            let at = edges.partition_point(|(other, _)| *other < distance);
            edges.insert(at, (distance, Edge { to: *next, length }));
        }
        edges.into_iter().map(|(_, edge)| edge).collect()
    }

    /// The length of the way beside somebody who stands on an edge.
    fn around_somebody(&self, from: Vec2, to: Vec2) -> Option<f32> {
        let blocks = self.terrain.creature_on(self.walker, from.extend(0.0), to.extend(0.0), Crowd::Blocks)?;
        let aside = (to - from).normalize_or_zero().perp() * (blocks.body.radius + self.walker.body.radius);
        let beside = blocks.position.truncate() + aside;
        Some(from.distance(beside) + beside.distance(to))
    }
}

/// What the search knows about points that it has come to: how long the way there was, and how much was left. The
/// original's table has two places for each number that it makes of a position (K1 0x004bbf20, 0x004bc010).
struct Seen(Vec<[Option<(Vec2, f32, f32)>; 2]>);

impl Default for Seen {
    fn default() -> Self {
        Self(vec![[None; 2]; 256])
    }
}

impl Seen {
    fn place(position: Vec2) -> usize {
        (17 * position.x as i64 + 23 * position.y as i64 + 6000).rem_euclid(256) as usize
    }

    fn knows_better(&self, position: Vec2, cost: f32, left: f32) -> bool {
        let entries = self.0[Self::place(position)].iter().flatten();
        entries
            .clone()
            .find(|entry| entry.0 == position)
            .is_some_and(|(_, before, then)| cost > *before || *then >= left)
    }

    fn remember(&mut self, position: Vec2, cost: f32, left: f32) {
        let [first, second] = &mut self.0[Self::place(position)];
        let keeps = first.is_some_and(|(other, before, then)| {
            other != position && (before < cost || before == cost && then <= left)
        });
        *(if keeps { second } else { first }) = Some((position, cost, left));
    }
}
