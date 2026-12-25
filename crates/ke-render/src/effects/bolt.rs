use ke_formats::model;
use ke_math::{Quat, Vec3};

use super::STEP;
use super::emitter::{EmitterInput, Lightning, Picture, beside, bezier};
use super::place::{turn_between, unit, z_axis};
use super::random::{Random, whole};

/// A bolt of lightning, or another beam, with its branches (K1 0x00498b80, K2 0x004fe770).
///
/// The curve of the bolt goes through control points, which get new places every now and then. Its points stray from the
/// curve, and do so anew more often. Between that the bolt follows its two ends as if it were stiff.
///
/// The original can also let a bolt start at a random place and leave streaks. None of the games' bolts does.
#[derive(Clone, Debug, Default)]
pub(super) struct Bolt {
    main: Option<Strand>,
    branches: Vec<Strand>,
    /// How many of the branches can be seen.
    active: usize,
}

/// The bolt itself, or one of its branches.
#[derive(Clone, Debug)]
pub(super) struct Strand {
    is_branch: bool,
    /// How many points it has. That is settled when it comes into being, and for a branch each time it leaves the bolt.
    count: usize,
    pub(super) points: Vec<Point>,
    controls: Vec<Control>,
    from: Vec3,
    to: Vec3,
    /// How far the end aims beside the target.
    target_size: f32,
    /// How large a branch is, compared with the bolt.
    pub(super) size: f32,
    /// The point of the bolt where a branch begins.
    root: usize,
    /// The direction in which points stray.
    across: Vec3,
    /// Seconds since the points strayed anew, and since the control points got new places.
    since_strayed: f32,
    since_bent: f32,
    /// Where it began and how it went when it last followed its ends.
    last_from: Vec3,
    last_way: Vec3,
}

/// A point of a strand.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Point {
    on_curve: Vec3,
    offset: Vec3,
    /// Where it was in the step before.
    pub(super) before: Vec3,
    age: f32,
    pub(super) picture: Picture,
}

/// A point that the curve goes through, and the way it goes on there.
#[derive(Clone, Copy, Debug, Default)]
struct Control {
    /// Where it is when it doesn't stray.
    rest: Bend,
    /// It moves from one place to the other until it gets the next one.
    old: Bend,
    new: Bend,
}

#[derive(Clone, Copy, Debug, Default)]
struct Bend {
    position: Vec3,
    tangent: Vec3,
}

/// Which ways the curve leaves the start of a strand and reaches its end.
struct Ways {
    /// The Z axis of the emitter in the space of its parent. The curve at rest leaves this way, however the model is turned.
    at_rest: Vec3,
    /// The Z axis of the emitter in the world.
    start: Vec3,
    /// The Z axis of the target.
    end: Vec3,
}

impl Ways {
    /// Those of a branch, whatever the emitter does.
    const UPRIGHT: Self = Self { at_rest: Vec3::Z, start: Vec3::Z, end: Vec3::Z };
}

/// More branches and points than any bolt of the games has. They protect against numbers of a broken file.
const MOST_BRANCHES: u32 = 64;
const MOST_POINTS: i32 = 4096;

/// How much longer than its delay a strand has waited that gets a new shape at once.
const AT_ONCE: f32 = 0.01;

impl Bolt {
    /// Lets a step go by. There is no bolt without a target.
    pub(super) fn step(&mut self, node: &model::Emitter, input: &EmitterInput<'_>, random: &mut Random) {
        let numbers = &input.values.lightning;
        let Some(target) = &input.target else {
            self.main = None;
            self.active = 0;
            return;
        };
        let ways = Ways { at_rest: z_axis(input.local_turn), start: input.place.z_axis(), end: target.z_axis() };
        if self.main.is_none() {
            self.main = Some(Strand::new(numbers, &ways, input.place.position, target.position));
            self.branches = vec![Strand::branch(numbers); node.branch_count.min(MOST_BRANCHES) as usize];
        }
        let Some(main) = &mut self.main else { return };
        (main.from, main.to, main.target_size) = (input.place.position, target.position, input.values.target_size);
        let has_bent = main.grow_older(STEP, node, input, &ways, random);
        if has_bent && !self.branches.is_empty() {
            self.active = random.below(self.branches.len() as i32 + 1) as usize;
            for branch in &mut self.branches[..self.active] {
                branch.leave(main, input, random);
                branch.since_bent = numbers.control_delay;
            }
        }
        let branches = &mut self.branches[..self.active];
        if main.since_strayed <= numbers.delay {
            let (start, turn) = (main.last_from, main.follow());
            for branch in branches.iter_mut() {
                branch.begin_at(main.points[branch.root].position());
                branch.to = main.from + turn * (branch.to - start);
            }
        } else if main.stray(numbers, &ways, random) {
            for branch in branches.iter_mut() {
                branch.begin_at(main.points[branch.root].position());
                (branch.last_from, branch.last_way) = (branch.from, branch.to - branch.from);
            }
        }
        for branch in branches {
            // The branches of a bolt that got a new shape get one, too.
            let passed = if has_bent { numbers.delay + AT_ONCE } else { STEP };
            branch.grow_older(passed, node, input, &Ways::UPRIGHT, random);
            if branch.points.is_empty() {
                continue;
            }
            if branch.since_strayed <= numbers.delay {
                branch.follow();
            } else {
                branch.stray(numbers, &Ways::UPRIGHT, random);
            }
            branch.turn_pictures(node, input, random);
        }
        main.turn_pictures(node, input, random);
    }

    /// The branches that can be seen, then the bolt: the order in which the original draws them (K1 0x0049b680).
    pub(super) fn strands(&self) -> impl Iterator<Item = &Strand> {
        self.branches[..self.active].iter().chain(&self.main)
    }
}

impl Strand {
    /// A bolt between two points (K1 0x00494da0).
    fn new(numbers: &Lightning, ways: &Ways, from: Vec3, to: Vec3) -> Self {
        let mut strand = Self {
            is_branch: false,
            from,
            to,
            across: across(to - from),
            last_from: from,
            last_way: to - from,
            // It gets its first shape at once.
            since_strayed: f32::MAX,
            since_bent: f32::MAX,
            controls: vec![Control::default(); wanted_controls(numbers, from.distance(to))],
            ..Self::branch(numbers)
        };
        strand.lay_out(numbers, ways);
        for control in &mut strand.controls {
            control.new = control.rest;
        }
        strand.count = strand.wanted_points(numbers);
        strand
    }

    /// A branch that hasn't left the bolt yet (K1 0x0049ce30).
    fn branch(numbers: &Lightning) -> Self {
        Self {
            is_branch: true,
            count: 0,
            points: Vec::new(),
            controls: vec![Control::default(); 2],
            from: Vec3::ZERO,
            to: Vec3::ZERO,
            target_size: 0.0,
            size: 1.0,
            root: 0,
            across: Vec3::ZERO,
            since_strayed: numbers.delay,
            since_bent: numbers.control_delay,
            last_from: Vec3::ZERO,
            last_way: Vec3::ZERO,
        }
    }

    /// How many points it has for its length.
    fn wanted_points(&self, numbers: &Lightning) -> usize {
        ((self.from.distance(self.to) * numbers.subdivision + 2.0) as i32).clamp(2, MOST_POINTS) as usize
    }

    /// Lets time go by for the points and the curve. Returns whether the curve got a new shape.
    fn grow_older(
        &mut self,
        passed: f32,
        node: &model::Emitter,
        input: &EmitterInput<'_>,
        ways: &Ways,
        random: &mut Random,
    ) -> bool {
        let numbers = &input.values.lightning;
        self.since_strayed += passed;
        let known = self.points.len();
        self.points.resize(self.count, Point { on_curve: self.from, ..Point::default() });
        for point in self.points.iter_mut().skip(known) {
            point.picture = Picture::first(input.values, node.flags, random);
        }
        if self.points.is_empty() {
            return false;
        }
        for point in &mut self.points {
            point.before = point.position();
            point.picture.restart(&mut point.age);
            point.age += passed;
        }
        self.since_bent += passed;
        if self.since_bent <= numbers.control_delay {
            if node.control_point_smoothing != 0 && !self.is_branch {
                let last = self.points.len() - 1;
                self.place_on_curve(self.since_bent / numbers.control_delay, 1..last);
            }
            return false;
        }
        self.since_bent = 0.0;
        if let [first, .., last] = &mut self.controls[..] {
            (first.rest.position, last.rest.position) = (self.from, self.to);
        }
        self.bend(numbers, ways, random);
        self.since_strayed = numbers.delay + AT_ONCE;
        true
    }

    /// Puts the control points at rest on the curve between the two ends, which stay where they are.
    fn lay_out(&mut self, numbers: &Lightning, ways: &Ways) {
        let last = self.controls.len() - 1;
        let (from, to) = (self.from, self.to);
        let length = numbers.tangent_length;
        let curve = [from, from + ways.at_rest * length, to + ways.end * length, to];
        for (index, control) in self.controls.iter_mut().enumerate() {
            let share = index as f32 / last as f32;
            control.rest = match index {
                0 => Bend { position: from, tangent: ways.at_rest * length },
                _ if index == last => Bend { position: to, tangent: unit(to - from) * length },
                _ => Bend {
                    position: bezier(curve[0], curve[1], curve[2], curve[3], share),
                    tangent: unit(slope(&curve, share)) * length,
                },
            };
        }
    }

    /// Gives the control points new places, and the points of the strand theirs on the curve (K1 0x00497c60).
    fn bend(&mut self, numbers: &Lightning, ways: &Ways, random: &mut Random) {
        let count = wanted_controls(numbers, self.from.distance(self.to));
        if count != self.controls.len() {
            self.controls.resize(count, Control::default());
            self.lay_out(numbers, ways);
        }
        let (radius, spread) = (whole(numbers.control_radius, 100.0), whole(numbers.tangent_spread, 100.0));
        let length = numbers.tangent_length;
        let last = count - 1;
        for (index, control) in self.controls.iter_mut().enumerate() {
            control.old = control.new;
            control.new = control.rest;
            if index == 0 {
                control.new.tangent = ways.start * length;
            } else if index == last {
                control.new.tangent = unit(self.to - self.from) * length;
            } else {
                if radius != 0 {
                    let away = hundredths(radius, random);
                    let around = Quat::from_rotation_x((random.below(360) as f32).to_radians());
                    control.new.position += around * (self.across * away);
                }
                if spread != 0 {
                    let [flat, steep] = [hundredths(spread, random), hundredths(spread, random)].map(f32::to_radians);
                    let turn = Quat::from_rotation_z(flat) * Quat::from_rotation_x(steep);
                    control.new.tangent = turn * control.rest.tangent;
                }
            }
            if self.is_branch {
                control.old.position = control.new.position;
            }
        }
        self.place_on_curve(0.0, 1..self.points.len().saturating_sub(1));
    }

    /// Puts some points on the curve through the control points, which are `share` of the way from their old places to
    /// their new ones.
    fn place_on_curve(&mut self, share: f32, points: std::ops::Range<usize>) {
        let count = self.points.len();
        let segments = self.controls.len() - 1;
        for index in points {
            // The place along the whole strand, counted in segments.
            let along = index as f32 / (count - 1) as f32 * segments as f32;
            let segment = (along as usize).min(segments - 1);
            let [a, b] = [segment, segment + 1].map(|control| self.controls[control].at(share));
            let rest = (along - segment as f32).clamp(0.0, 1.0);
            self.points[index].on_curve =
                bezier(a.position, a.position + a.tangent, b.position - b.tangent, b.position, rest);
        }
    }

    /// Lets the points stray anew. Returns whether the strand has a length at all.
    fn stray(&mut self, numbers: &Lightning, ways: &Ways, random: &mut Random) -> bool {
        let last = self.points.len() - 1;
        self.points[0].on_curve = self.from;
        self.points[last].on_curve = self.to;
        if self.target_size != 0.0 {
            let end = self.to + beside(self.target_size, random);
            self.points[last].on_curve = end;
            let controls = self.controls.len();
            self.controls[controls - 1].rest.position = end;
            if controls == 2 {
                self.bend(numbers, ways, random);
            } else {
                self.controls[controls - 1].new.position = end;
                let share = if numbers.control_delay > 0.0 { self.since_bent / numbers.control_delay } else { 0.0 };
                let first = (self.points.len() as f32 * (controls - 2) as f32 / (controls - 1) as f32) as usize + 1;
                self.place_on_curve(share, first..last);
            }
        }
        let way = self.points[0].on_curve - self.points[last].on_curve;
        if way == Vec3::ZERO {
            return false;
        }
        self.since_strayed = 0.0;
        let count = self.points.len() as f32;
        let along = unit(way) * (way.length() / count * 0.5 * numbers.scale);
        let zigzag = numbers.zigzag as i32;
        let axis = unit(self.to - self.from);
        let mut across = self.across;
        let mut turned = 0;
        for (index, point) in self.points[..last].iter_mut().enumerate().skip(1) {
            if zigzag != 0 {
                let turn = random.below(zigzag);
                turned += if random.is_odd() { 360 - turn } else { turn };
                across = Quat::from_axis_angle(axis, (turned as f32).to_radians()) * across;
            }
            let share = index as f32 / count;
            let bulge = 2.0 * share.min(1.0 - share) * numbers.radius;
            let away = across * (bulge * random.below(100) as f32 * 0.01);
            let ahead = along * (random.below(100) as f32 * 0.01);
            point.offset = if random.is_odd() { away - ahead } else { away + ahead };
        }
        true
    }

    /// Moves and turns the strand with its ends. Returns the turn.
    fn follow(&mut self) -> Quat {
        let way = self.to - self.from;
        let turn = turn_between(unit(self.last_way), unit(way));
        let (from, last_from) = (self.from, self.last_from);
        let moved = |point: Vec3| from + turn * (point - last_from);
        for point in &mut self.points {
            point.on_curve = moved(point.on_curve);
        }
        for control in &mut self.controls {
            control.rest = Bend { position: moved(control.rest.position), tangent: turn * control.rest.tangent };
        }
        (self.last_from, self.last_way) = (from, way);
        turn
    }

    /// Lets a branch leave the bolt at a random point, either for somewhere beside it or for the target (K1 0x00491a50).
    fn leave(&mut self, main: &Self, input: &EmitterInput<'_>, random: &mut Random) {
        let numbers = &input.values.lightning;
        self.size = random.below(80) as f32 * 0.01 + 0.1;
        self.root = ((main.points.len() as f32 * self.size) as usize).min(main.points.len() - 1);
        self.from = main.points[self.root].on_curve;
        let (around, down) = (random.below(360) as f32, -(random.below(45) as f32));
        let turn = Quat::from_rotation_z(down.to_radians()) * Quat::from_rotation_y(around.to_radians());
        let tangent = turn * (main.across * numbers.tangent_length);
        self.controls.resize(2, Control::default());
        self.controls[0].rest = Bend { position: self.from, tangent };
        if self.size <= 0.5 {
            let way = main.points[main.points.len() - 1].on_curve - main.points[0].on_curve;
            let reach = (random.below(75) as f32 * 0.01 + 0.25) * (way.length() * 0.5);
            self.to = self.from;
            self.count = 0;
            if reach != 0.0 {
                let around = Quat::from_rotation_x((random.below(360) as f32).to_radians());
                let ahead = way * (random.below(25) as f32 * 0.01 + 0.25);
                self.to = self.from + around * (main.across * reach) + ahead;
                self.count = self.wanted_points(numbers);
            }
            self.target_size = 0.0;
            self.controls[1].rest = Bend { position: self.to, tangent };
            self.across = across(self.to - self.from);
        } else {
            // This kind keeps the direction in which it strayed the last time, or none.
            self.to = main.to;
            self.count = self.wanted_points(numbers);
            self.target_size = input.values.target_size;
            let tangent = main.controls[main.controls.len() - 1].rest.tangent;
            self.controls[1].rest = Bend { position: self.to, tangent };
        }
        (self.last_from, self.last_way) = (self.from, self.to - self.from);
    }

    fn begin_at(&mut self, point: Vec3) {
        self.from = point;
        (self.controls[0].old.position, self.controls[0].new.position) = (point, point);
    }

    fn turn_pictures(&mut self, node: &model::Emitter, input: &EmitterInput<'_>, random: &mut Random) {
        for point in &mut self.points {
            point.picture.turn(&mut point.age, input.values, node.flags, random);
        }
    }
}

impl Point {
    /// Where it is drawn.
    pub(super) fn position(&self) -> Vec3 {
        self.on_curve + self.offset
    }
}

impl Control {
    fn at(&self, share: f32) -> Bend {
        Bend {
            position: self.old.position.lerp(self.new.position, share),
            tangent: self.old.tangent.lerp(self.new.tangent, share),
        }
    }
}

/// How many control points a strand of this length has, its ends included.
fn wanted_controls(numbers: &Lightning, length: f32) -> usize {
    ((length * numbers.control_points + 0.5) as i32).clamp(0, MOST_POINTS) as usize + 2
}

/// The direction in which the points of a strand stray at first. It isn't quite across the strand.
fn across(way: Vec3) -> Vec3 {
    let direction = unit(way);
    Vec3::new(-direction.y, direction.z, -direction.x)
}

/// The way that a cubic curve goes at a point of it.
fn slope([a, b, c, d]: &[Vec3; 4], share: f32) -> Vec3 {
    let rest = 1.0 - share;
    (*b - *a) * (3.0 * rest * rest) + (*c - *b) * (6.0 * rest * share) + (*d - *c) * (3.0 * share * share)
}

/// A random number of hundredths below `limit`, with a random sign.
fn hundredths(limit: i32, random: &mut Random) -> f32 {
    let number = random.below(limit) as f32 * 0.01;
    if random.is_odd() { -number } else { number }
}

#[cfg(test)]
mod tests;
