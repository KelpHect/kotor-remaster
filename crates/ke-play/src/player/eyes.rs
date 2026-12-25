//! Ways that the player finds with his own eyes.
//!
//! The game looks for a way along the points of the area and gives up when something has fallen between them. A person who
//! steers by hand goes around it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

use ke_game::movement::Footing;
use ke_math::{Vec2, Vec3};

/// How far apart the places are that the player looks at, in metres.
const CELL: f32 = 0.4;

/// A place that the player looks at: how many cells it is away from the start.
type Cell = (i32, i32);

/// A place that the player knows how to get to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Known {
    cell: Cell,
    /// How long the way is to it, and at least from there to the goal.
    length: f32,
    rest: f32,
}

impl Eq for Known {}

impl Ord for Known {
    /// The one with the shortest whole way is the greatest, because a heap gives that first.
    fn cmp(&self, other: &Self) -> Ordering {
        let whole = |known: &Self| known.length + known.rest;
        whole(other).total_cmp(&whole(self)).then(self.cell.cmp(&other.cell))
    }
}

impl PartialOrd for Known {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The shortest way around everything to a place that is as near to the goal as `stop`: its points, the last one last.
pub(super) fn look_around(from: Vec3, goal: Vec3, stop: f32, footing: &Footing<'_>) -> Option<Vec<Vec3>> {
    /// After how many places the player gives up.
    const MOST: usize = 40_000;
    let place = |cell: Cell| {
        let offset = Vec2::new(cell.0 as f32, cell.1 as f32) * CELL;
        if cell == (0, 0) { from } else { footing.on_floor(from.truncate() + offset) }
    };
    let rest = |cell: Cell| (goal - place(cell)).truncate().length();
    let mut lengths = BTreeMap::from([((0, 0), 0.0)]);
    let mut before: BTreeMap<Cell, Cell> = BTreeMap::new();
    let mut open = BinaryHeap::from([Known { cell: (0, 0), length: 0.0, rest: rest((0, 0)) }]);
    while let Some(Known { cell, length, rest: left }) = open.pop() {
        if left <= stop.max(CELL) {
            let mut cells = vec![cell];
            while let Some(earlier) = cells.last().and_then(|cell| before.get(cell)) {
                cells.push(*earlier);
            }
            let places: Vec<Vec3> = cells.into_iter().rev().map(place).collect();
            return Some(straighten(&places, footing));
        }
        if lengths.get(&cell).is_some_and(|known| *known < length) {
            continue;
        }
        if lengths.len() > MOST {
            return None;
        }
        for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let next = (cell.0 + x, cell.1 + y);
            let step = Vec2::new(x as f32, y as f32).length() * CELL;
            let is_longer = lengths.get(&next).is_some_and(|known| *known <= length + step);
            if is_longer || !footing.leads(place(cell), place(next)) {
                continue;
            }
            lengths.insert(next, length + step);
            before.insert(next, cell);
            open.push(Known { cell: next, length: length + step, rest: rest(next) });
        }
    }
    None
}

/// Leaves out the points of a way between which the leader can go straight. The first one, where he stands, goes, too.
fn straighten(places: &[Vec3], footing: &Footing<'_>) -> Vec<Vec3> {
    /// How many points ahead the player looks.
    const AHEAD: usize = 60;
    let mut way = Vec::new();
    let mut at = 0;
    while at + 1 < places.len() {
        let last = (at + AHEAD).min(places.len() - 1);
        let clear = (at + 2..=last).rev().find(|next| footing.leads(places[at], places[*next]));
        at = clear.unwrap_or(at + 1);
        way.push(places[at]);
    }
    way
}
