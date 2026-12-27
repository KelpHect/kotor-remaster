//! Finding a way from one place to another (K1 0x004c3260).

use ke_formats::Pth;
use ke_math::{Vec2, Vec3};

use super::smooth::smooth;
use super::terrain::{Line, Terrain, Walker, Way};
use super::walk::Search;
use super::{grid, points};

/// What somebody looks for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    pub start: Vec3,
    pub goal: Vec3,
    /// How near is near enough, in metres.
    pub range: f32,
    /// Whether the way goes to the goal itself all the same. The walk ends in range then, once the goal is in sight.
    pub is_to_goal: bool,
    /// What to do when the straight way isn't free.
    pub search: Search,
    /// Whether to look on a grid, also when the area has path points.
    pub is_on_grid: bool,
    /// Whether nobody of the party is in the area. The original only looks along the straight way then, to save time.
    pub is_unwatched: bool,
}

/// A way that was found.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    /// Where the walk starts: somewhere else than asked for when nobody can stand there.
    pub start: Vec3,
    /// Where it was to end, moved in the same way. The last point can lie before it.
    pub goal: Vec3,
    /// The way, with its start.
    pub points: Vec<Vec2>,
}

/// Looks for a way: straight, on a grid or along the path points of the area, and at last as far as it goes straight.
pub(super) fn plan(terrain: &Terrain<'_>, paths: Option<&Pth>, walker: &Walker, request: &Request) -> Option<Plan> {
    let Request { mut start, mut goal, .. } = *request;
    let radius = walker.body.radius;
    let is_clear = |from: Vec2, to: Vec2| terrain.is_clear(walker, from, to);
    let straight_to = |start: Vec3, goal: Vec3, end: Vec2| Plan { start, goal, points: vec![start.truncate(), end] };

    let aim = if request.is_to_goal { goal.truncate() } else { aim(start.truncate(), goal.truncate(), request.range) };
    let straight = terrain.way(walker, start.truncate(), aim, radius);
    if straight == Way::Clear {
        return Some(straight_to(start, goal, aim));
    }
    let way = if request.search == Search::Straight {
        let part = farthest(start.truncate(), aim, is_clear);
        if let Some(end) = part {
            return Some(straight_to(start, goal, end));
        }
        None
    } else if request.is_unwatched {
        None
    } else if let Some(paths) = paths.filter(|paths| !request.is_on_grid && !paths.points.is_empty()) {
        // One can neither start nor end where nobody can stand. The walk to such a place ends beside it.
        let moved = |place: Vec3| {
            if terrain.can_stand(walker, place) { None } else { terrain.safe_place(walker, place, 2.0, Line::Free) }
        };
        (start, goal) = (moved(start).unwrap_or(start), moved(goal).unwrap_or(goal));
        let more = |from: Vec2, to: Vec2| terrain.way(walker, from, to, radius + 0.001) == Way::Clear;
        points::find(terrain, paths, walker, start, goal).map(|way| smooth(&way, 5.0, more, is_clear))
    } else {
        let way = grid::find(&is_clear, start.truncate(), goal.truncate(), radius, request.range);
        way.map(|way| smooth(&way, 1.1, is_clear, is_clear))
    };
    if let Some(points) = way {
        return Some(Plan { start, goal, points });
    }
    match request.search {
        Search::AroundOrStay => return None,
        Search::Around if straight == Way::Wall => return None,
        Search::Around | Search::Straight => {}
    }
    let end = farthest(start.truncate(), goal.truncate(), is_clear)?;
    Some(straight_to(start, goal, end))
}

/// The point to go to when the goal needs to be reached only so far: just inside the range, on the straight way.
fn aim(start: Vec2, goal: Vec2, range: f32) -> Vec2 {
    let way = start - goal;
    let distance = way.length();
    if range <= 0.001 || distance < 0.0001 {
        goal
    } else if distance > range {
        goal + way * ((range - 0.001) / distance)
    } else {
        start
    }
}

/// The farthest point on a straight way that six tries find.
fn farthest(start: Vec2, end: Vec2, is_clear: impl Fn(Vec2, Vec2) -> bool) -> Option<Vec2> {
    let mut farthest = None;
    halve(|share| {
        let point = start.lerp(end, share);
        let is_clear = is_clear(start, point);
        if is_clear {
            farthest = Some(point);
        }
        Some(is_clear)
    });
    farthest
}

/// Looks for the largest good share of something with six tries: a half, then a quarter more or less, and so on. A try
/// without an answer leaves the share as it is.
pub(super) fn halve(mut is_good: impl FnMut(f32) -> Option<bool>) {
    let (mut share, mut step) = (0.5_f32, 0.25_f32);
    while step > 0.005 {
        match is_good(share) {
            Some(true) => share += step,
            Some(false) => share -= step,
            None => {}
        }
        step *= 0.5;
    }
}
