//! The search for a short way on a grid (K1 0x004c1a00, 0x004c0930, 0x004bcee0).

use std::collections::BTreeMap;

use ke_math::Vec2;

/// A corner of the grid: how many steps to the right of the straight way, and how many from the goal towards the start.
type Node = (i32, i32);

/// A search with a limit that grows from pass to pass.
struct Search<'a, F> {
    is_clear: &'a F,
    start: Vec2,
    goal: Vec2,
    /// A step to the right, and one from the goal towards the start.
    right: Vec2,
    back: Vec2,
    /// How many steps around the goal are near enough.
    tolerance: i32,
    path: Vec<Node>,
    /// How many corners the pass has looked at.
    looked_at: u32,
    seen: Seen,
    /// What `is_clear` has answered, by the corner where the line begins, or none for the start, and the one where it ends.
    /// Every pass asks about the same lines again, and an answer takes far longer than to look it up.
    answers: BTreeMap<(Option<Node>, Node), bool>,
}

/// After so many corners a pass gives up.
const MOST_NODES: u32 = 64;

/// Looks for a way from start to goal in steps as wide as the body. It ends at most `range` away from the goal.
/// `is_clear` says whether one can go straight from one point to another.
///
/// The first point is the start itself.
pub(super) fn find(
    is_clear: &impl Fn(Vec2, Vec2) -> bool,
    start: Vec2,
    goal: Vec2,
    radius: f32,
    range: f32,
) -> Option<Vec<Vec2>> {
    let step = radius.max(0.1);
    let back = (start - goal).try_normalize().unwrap_or(Vec2::X) * step;
    let rows = ((start - goal).length() / step + 0.5) as i32;
    let tolerance = if range > 0.0 { (range / radius) as i32 } else { 0 };
    let mut search = Search {
        is_clear,
        start,
        goal,
        right: -back.perp(),
        back,
        tolerance,
        path: Vec::new(),
        looked_at: 0,
        seen: Seen::default(),
        answers: BTreeMap::new(),
    };
    for limit in (rows + 4..=rows + 36).step_by(2) {
        search.looked_at = 0;
        search.path.clear();
        if search.visit((0, rows), 0, limit) {
            let ways = search.path[1..].iter().map(|node| search.place(*node));
            return Some(std::iter::once(start).chain(ways).collect());
        }
    }
    None
}

/// How many steps a corner is away when one goes along the lines of the grid.
fn steps((x, y): Node) -> i32 {
    x.abs() + y.abs()
}

impl<F: Fn(Vec2, Vec2) -> bool> Search<'_, F> {
    fn place(&self, (x, y): Node) -> Vec2 {
        self.goal + self.right * x as f32 + self.back * y as f32
    }

    /// Whether one can go straight from a corner, or from the start, to another corner.
    fn is_clear(&mut self, origin: Option<Node>, end: Node) -> bool {
        if let Some(answer) = self.answers.get(&(origin, end)) {
            return *answer;
        }
        let from = origin.map_or(self.start, |node| self.place(node));
        let answer = (self.is_clear)(from, self.place(end));
        self.answers.insert((origin, end), answer);
        answer
    }

    /// Goes on from a corner that was reached with `cost` steps, when `left` more are allowed.
    fn visit(&mut self, node: Node, cost: i32, left: i32) -> bool {
        self.path.push(node);
        let is_near = node.0 * node.0 + node.1 * node.1 <= self.tolerance * self.tolerance;
        if node == (0, 0) || is_near && self.path.len() > 1 {
            return true;
        }
        if left >= steps(node) - self.tolerance && !self.seen.knows_better(node, cost, left) {
            self.looked_at += 1;
            let origin = (cost != 0).then_some(node);
            for (price, next) in self.next(origin, node, cost, left) {
                if self.looked_at >= MOST_NODES {
                    break;
                }
                if self.visit(next, cost + price, left - price) {
                    return true;
                }
            }
            self.seen.remember(node, cost, left);
        }
        self.path.pop();
        false
    }

    /// The corners to try from here, with the steps they cost.
    fn next(&mut self, origin: Option<Node>, node: Node, cost: i32, left: i32) -> Vec<(i32, Node)> {
        if (left == 4 || left > 4 && cost % 6 == 4)
            && let Some(next) = self.towards_goal(origin, node)
        {
            return vec![(steps((next.0 - node.0, next.1 - node.1)), next)];
        }
        let mut found: Vec<(i32, Node)> = Vec::with_capacity(8);
        for down in -1..=1 {
            for across in -1..=1 {
                let next = (node.0 + across, node.1 + down);
                if next != node && self.is_clear(origin, next) {
                    // Nearer ones first, and of two alike the later one.
                    let at = found.partition_point(|(_, other)| steps(*other) < steps(next));
                    found.insert(at, (across.abs() + down.abs(), next));
                }
            }
        }
        found
    }

    /// The goal, when the way to it is clear, or the farthest corner in its direction.
    fn towards_goal(&mut self, origin: Option<Node>, (x, y): Node) -> Option<Node> {
        let mut end = (0, 0);
        let mut is_worth_it = true;
        if self.tolerance > 1 {
            // Not the goal itself, but near enough to it.
            let distance = ((x * x + y * y) as f32).sqrt();
            let part = |steps: i32| (steps as f32 / distance * self.tolerance as f32 * 0.833_333_3) as i32;
            end = (part(x), part(y));
            is_worth_it = x * x + y * y >= self.tolerance * self.tolerance;
        }
        if is_worth_it && self.is_clear(origin, end) {
            return Some(end);
        }
        let mut farthest = None;
        super::plan::halve(|share| {
            let part = |from: i32, to: i32| from + (share * (to - from) as f32) as i32;
            let next = (part(x, end.0), part(y, end.1));
            if next == (x, y) {
                return None;
            }
            let is_clear = self.is_clear(origin, next);
            if is_clear {
                farthest = Some(next);
            }
            Some(is_clear)
        });
        farthest
    }
}

/// What the search knows about corners that it has left again: with how many steps it came there, and how many were left.
///
/// The original keeps them in a small table in which later ones cover earlier ones. The first half of it stays empty,
/// because its places start with a cost that nothing can be below.
struct Seen(Box<[Option<(Node, i32, i32)>; 256]>);

impl Default for Seen {
    fn default() -> Self {
        Self(Box::new([None; 256]))
    }
}

impl Seen {
    fn place((x, y): Node) -> usize {
        (17 * x + 23 * y + 6000).rem_euclid(256) as usize
    }

    /// Whether there is no use in going on from here, because it was reached before with fewer steps or with no fewer left.
    fn knows_better(&self, node: Node, cost: i32, left: i32) -> bool {
        self.0[Self::place(node)].is_some_and(|(other, before, then)| other == node && (cost > before || then >= left))
    }

    fn remember(&mut self, node: Node, cost: i32, left: i32) {
        self.0[Self::place(node)] = Some((node, cost, left));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Looks for a way from (5, 0) to the origin with a wall of some length halfway. Gives back the way and what it asked.
    fn search(wall: f32) -> (Option<Vec<Vec2>>, Vec<(Vec2, Vec2)>) {
        let asked = RefCell::new(Vec::new());
        let is_clear = |from: Vec2, to: Vec2| {
            asked.borrow_mut().push((from, to));
            let crosses = (from.x - 2.5) * (to.x - 2.5) <= 0.0;
            !(crosses && (from.y.abs() <= wall || to.y.abs() <= wall))
        };
        let way = find(&is_clear, Vec2::new(5.0, 0.0), Vec2::ZERO, 0.5, 0.0);
        (way, asked.into_inner())
    }

    #[test]
    fn a_way_leads_around_a_wall_and_nobody_asks_twice_about_a_line() {
        let (way, _) = search(1.0);
        let way = way.expect("a way around");
        assert_eq!((way[0], way.last().copied()), (Vec2::new(5.0, 0.0), Some(Vec2::ZERO)));
        assert!(way.iter().any(|point| point.y.abs() > 1.0), "{way:?}");

        let (way, asked) = search(100.0);
        assert_eq!(way, None);
        // The first corner is asked about as the start and as a corner.
        let times = |line| asked.iter().filter(|other| *other == line).count();
        assert!(asked.iter().all(|line| times(line) <= 2));
    }
}
