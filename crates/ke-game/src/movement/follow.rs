//! How companions follow the leader: on the trail that he leaves, or beside it (K1 0x0051c360).
//!
//! The leader leaves a point every half metre. Each of the two companions has a goal on this trail, one two metres behind
//! him and the other four. The goals stay where they are until the leader is seven metres away from the last companion; then
//! they move along. A companion walks beside the trail as long as there is room, on the trail otherwise, and looks for a way
//! of its own only when it can't see the trail.

use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use super::order::Order;
use super::terrain::{Line, Terrain, Walker, Way};
use super::walk::{self, Gait, STEP, Walk};
use crate::animation::{self, Animation};
use crate::content::Content;
use crate::event::Signal;
use crate::object::Object;
use crate::script::Ctx;
use crate::task::Task;
use crate::trigger;
use crate::world::World;

/// Where the leader has gone lately, and how far his companions have come.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Trail {
    /// The points, in a ring. There are none before the leader has arrived somewhere.
    points: Vec<Point>,
    /// The number of the next point.
    head: u32,
    /// How many points there are, at most all of the ring.
    count: u32,
    /// Where the leader was in the last step.
    last: Point,
    followers: [Follower; 2],
    /// Whether the two companions have changed sides, because the leader has turned back.
    is_mirrored: bool,
    leader: ObjectId,
}

/// Where the leader was, and which way he looked: an angle in radians against the clock from +X.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "TrailPoint")]
struct Point {
    place: Vec3,
    bearing: f32,
}

/// A place on the trail, and the number of the point that comes after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "TrailSpot")]
struct Spot {
    place: Vec3,
    next: u32,
}

/// A companion on the trail.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
struct Follower {
    creature: ObjectId,
    stage: Stage,
    /// How far it is on the trail, also when it walks beside it.
    spot: Spot,
    goal: Spot,
    /// Where it should be. Its body comes after.
    place: Vec3,
    /// In metres per second.
    speed: f32,
    facing: Vec2,
    /// How often it has tried in vain to go on.
    tries: u32,
    /// How many seconds it has been on the trail.
    on_trail: f32,
    /// Whether it waits until the leader is away, because he was somebody else before.
    waits: bool,
    /// Where the leader was when the companion set out on a way of its own.
    leader_at: Option<Vec3>,
}

/// What a companion does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "FollowStage")]
enum Stage {
    /// It begins.
    #[default]
    New,
    /// It waits until the leader has left a trail.
    Idle,
    /// It doesn't see the trail and looks for a way of its own.
    Lost,
    /// It moves in this way.
    Goes(Lane),
    /// It will do so as soon as its goal is ahead of it.
    Waits(Lane),
    /// Somebody stands on the trail. It goes on behind them.
    Stuck,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "FollowLane")]
enum Lane {
    /// Beside the trail.
    #[default]
    Beside,
    /// To the trail.
    ToTrail,
    /// On it.
    OnTrail,
    /// From the trail to the place beside it.
    ToSide,
}

/// Whether a companion has more to do in this step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    More,
    Done,
}

/// How many points the trail has.
const LENGTH: u32 = 100;
/// How far beside the leader and ahead of his place on the trail each of them walks (K1 0x00636170).
const SIDES: [Vec2; 2] = [Vec2::new(1.5, -0.7), Vec2::new(-1.5, 0.8)];
/// How far behind the leader each of them begins, in metres.
const BEHIND: [f32; 2] = [1.5, 3.0];
/// The square of the distance at which the leader is away.
const AWAY: f32 = 49.0;
/// How far companions look after the leader while they stand, in metres.
const WATCHES: f32 = 8.0;

/// Begins a new trail where the leader is now, after he has jumped or somebody else has become the leader. Companions stay
/// where they are if they can stand there (K1 0x00637890).
pub(super) fn begin_trail(world: &mut World, content: &Content) {
    let Some((leader, start)) = leader(world) else { return };
    let Some(walker) = Walker::of(world, content, leader) else { return };
    let mut trail = Trail::new(leader, start, &world.trail);
    let terrain = Terrain::new(world, content);
    let behind = BEHIND.map(|distance| start.place - Vec2::from_angle(start.bearing).extend(0.0) * distance);
    let behind = behind.into_iter().filter_map(|place| terrain.safe_place(&walker, place, 2.0, Line::Free));
    for place in behind.chain([start.place]) {
        trail.note(world, content, &terrain, &walker, Point { place, ..start });
    }
    world.trail = trail;
    for member in world.party.members().to_vec() {
        let Some(walker) = Walker::of(world, content, member) else { continue };
        let Some(place) = world.objects.get(member).map(Object::position) else { continue };
        let terrain = Terrain::new(world, content);
        if !terrain.can_stand(&walker, place)
            && let Some(place) = terrain.safe_place(&walker, place, 5.0, Line::Free)
        {
            trigger::jump(world, member, place);
        }
    }
}

/// The party leaves its area, and the trail stays there. Companions are in the next area before the leader arrives, and would
/// go back to where they followed him last.
pub(crate) fn forget_trail(world: &mut World) {
    world.trail.points.clear();
}

/// The party has arrived in an area: the companions stand beside the leader, and there is no trail yet (K1 0x00565b00).
pub(crate) fn arrive(world: &mut World, content: &Content) {
    let Some((leader, start)) = leader(world) else { return };
    world.trail = Trail::new(leader, start, &world.trail);
    gather(world, content, 0.0);
    for id in companions(world).collect::<Vec<_>>() {
        if let Some(object) = world.objects.get_mut(id) {
            object.orientation = Vec2::from_angle(start.bearing).extend(0.0);
        }
    }
}

/// Brings companions who are at least so many metres away from the leader to their places beside the trail. A conversation
/// does so with those who are 30 metres away (K1 0x0057a470).
pub(crate) fn gather(world: &mut World, content: &Content, distance: f32) {
    for (number, id) in distant(world, distance) {
        let goal = world.trail.followers[number].goal;
        let place = world.trail.beside(number, goal.place, world.trail.point(goal.next).bearing);
        put(world, content, id, place, 10.0);
    }
}

/// After a fight, companions who are more than 40 metres away appear at their goals on the trail (K1 0x004b6da0).
pub(crate) fn fetch_stragglers(world: &mut World, content: &Content) {
    if world.party.solo {
        return;
    }
    for (number, id) in distant(world, 40.0) {
        put(world, content, id, world.trail.followers[number].goal.place, 5.0);
    }
}

/// Puts a creature somewhere, or to a place within so many metres of it where it can stand.
pub(crate) fn put(world: &mut World, content: &Content, id: ObjectId, place: Vec3, reach: f32) {
    let walker = Walker::of(world, content, id);
    let free = walker.and_then(|walker| Terrain::new(world, content).safe_place(&walker, place, reach, Line::Any));
    world.objects.set_position(id, free.unwrap_or(place));
    begin_anew(world, id);
}

/// Puts somebody who has just joined on its place beside the trail, or on the trail itself when nobody can go straight from
/// there to the leader (K1 0x006be560).
pub(crate) fn bring(world: &mut World, content: &Content, id: ObjectId) {
    let Some((number, (leads, leader))) = number_of(world, id).zip(leader(world)) else { return };
    let goal = world.trail.followers[number].goal;
    // A new leader has left no trail yet.
    let (on_trail, bearing) = if world.trail.points.is_empty() || world.trail.leader != leads {
        (leader.place, leader.bearing)
    } else {
        (goal.place, world.trail.point(goal.next).bearing)
    };
    put(world, content, id, world.trail.beside(number, on_trail, bearing), 5.0);
    let Some((walker, object)) = Walker::of(world, content, id).zip(world.objects.get(id)) else { return };
    let (from, to) = (object.position(), leader.place);
    if way_between(world, &Terrain::new(world, content), &walker, from, to) != Way::Clear {
        put(world, content, id, on_trail, 5.0);
    }
}

/// The companions who are at least so many metres away from the leader, with their numbers.
fn distant(world: &World, distance: f32) -> Vec<(usize, ObjectId)> {
    let place = |id: ObjectId| world.objects.get(id).map(Object::position);
    let Some(leader) = place(world.party.leader()) else { return Vec::new() };
    let is_away = |id: ObjectId| place(id).is_some_and(|place| place.distance(leader) >= distance);
    companions(world).enumerate().filter(|(_, id)| is_away(*id)).collect()
}

/// The leader, and where he is.
fn leader(world: &World) -> Option<(ObjectId, Point)> {
    let object = world.objects.get(world.party.leader())?;
    let bearing = object.orientation.truncate().to_angle();
    Some((object.id(), Point { place: object.position(), bearing }))
}

/// The two who follow him.
fn companions(world: &World) -> impl Iterator<Item = ObjectId> {
    world.party.members().iter().copied().skip(1).take(2)
}

/// Notes where the leader is after a stride.
pub(super) fn leave_trail(world: &mut World, content: &Content, terrain: &Terrain<'_>, walker: &Walker) {
    let Some((_, point)) = leader(world) else { return };
    let mut trail = std::mem::take(&mut world.trail);
    trail.note(world, content, terrain, walker, point);
    world.trail = trail;
}

/// Lets a companion begin to follow from where it is now, because it has jumped or somebody has taken its tasks away
/// (K1 0x004ccd80).
pub(crate) fn begin_anew(world: &mut World, id: ObjectId) {
    if let Some(number) = number_of(world, id) {
        world.trail.followers[number].stage = Stage::New;
    }
}

/// Looks at the party before anybody has a turn: who leads it and who follows, and whether they have to go on
/// (K1 0x00637050).
pub(super) fn look_back(world: &mut World, content: &Content) {
    let Some((leader, start)) = leader(world) else { return };
    if world.trail.points.is_empty() {
        world.trail = Trail::new(leader, start, &world.trail);
    } else if world.trail.leader != leader {
        // K1 0x005f6b60.
        begin_trail(world, content);
        world.trail.followers.iter_mut().for_each(|follower| follower.waits = true);
        if let Some(object) = world.objects.get_mut(leader) {
            object.tasks.retain(|task| !matches!(task, Task::Move(Order::FollowLeader)));
        }
    }
    for number in 0..world.trail.followers.len() {
        let creature = companions(world).nth(number).unwrap_or_default();
        let follows = follows(world, creature);
        let follower = &mut world.trail.followers[number];
        if creature != follower.creature || !follows {
            (follower.creature, follower.stage) = (creature, Stage::New);
        }
    }
    let trail = &mut world.trail;
    let farthest = &trail.followers[trail.farthest()];
    let is_away = farthest.creature.is_valid() && farthest.spot.place.distance_squared(start.place) >= AWAY;
    if is_away && !trail.turn_back(content) {
        trail.set_goals(content);
    }
}

/// Whether somebody still wants to follow the leader.
fn follows(world: &World, id: ObjectId) -> bool {
    let is_following = |task: &Task| matches!(task, Task::Move(Order::FollowLeader));
    world.objects.get(id).is_some_and(|object| object.tasks.waiting().any(is_following))
}

/// Whether somebody does so now, and nothing else before.
pub(super) fn is_following(object: &Object) -> bool {
    matches!(object.tasks.waiting().next(), Some(Task::Move(Order::FollowLeader)))
}

/// Where a companion looks who follows: along its way, or to the leader. Everybody else looks where he faces.
pub(crate) fn facing(world: &World, id: ObjectId) -> Option<Vec3> {
    let follower = &world.trail.followers[number_of(world, id)?];
    world.objects.get(id).filter(|object| is_following(object)).map(|_| follower.facing.extend(0.0))
}

/// How far from the leader the goals are, on the average, in metres (K1 0x00634a70).
fn follow_range(content: &Content) -> f32 {
    const ROW: usize = 14;
    let table = content.table("ranges");
    table.and_then(|table| table.float(ROW, table.column("primaryrange"))).unwrap_or(5.0)
}

fn after(number: u32) -> u32 {
    (number + 1) % LENGTH
}

fn before(number: u32) -> u32 {
    (number + LENGTH - 1) % LENGTH
}

impl Trail {
    /// A trail without points. All goals are where the leader is. Who walks on which side stays as it was.
    fn new(leader: ObjectId, start: Point, old: &Self) -> Self {
        let spot = Spot { place: start.place, next: 0 };
        let followers = old.followers.each_ref().map(|old| Follower {
            creature: old.creature,
            spot,
            goal: spot,
            place: old.place,
            facing: Vec2::from_angle(start.bearing),
            waits: old.waits,
            ..Follower::default()
        });
        let points = vec![start; LENGTH as usize];
        Self { points, head: 0, count: 0, last: start, followers, is_mirrored: old.is_mirrored, leader }
    }

    fn point(&self, number: u32) -> Point {
        self.points.get((number % LENGTH) as usize).copied().unwrap_or_default()
    }

    fn add(&mut self, point: Point) {
        self.points[self.head as usize] = point;
        self.head = after(self.head);
    }

    /// The leader has come to a point (K1 0x00636a30).
    fn note(&mut self, world: &World, content: &Content, terrain: &Terrain<'_>, leader: &Walker, point: Point) {
        if self.points.is_empty() {
            return;
        }
        let newest = self.point(before(self.head));
        let is_clear = way_between(world, terrain, leader, newest.place, point.place) == Way::Clear;
        // Where he went around a corner, the last place from which one saw the point before belongs to the trail.
        if !is_clear {
            let corner = self.last.place;
            self.add(Point { place: corner, ..self.point(self.head) });
        }
        self.last = point;
        if newest.place.distance_squared(point.place) < 0.25 && is_clear {
            return;
        }
        self.add(point);
        self.count = (self.count + 1).min(LENGTH);
        if self.count < 3 {
            return;
        }
        let companions = world.party.members().len().saturating_sub(1);
        let is_away = self.followers[self.farthest()].spot.place.distance_squared(point.place) >= AWAY;
        let all_move = self.followers.iter().take(companions).all(|follower| follower.speed >= 0.1);
        if companions > 0 && (is_away || all_move) {
            self.straighten(world, content, terrain, leader);
        }
        // Who does something else begins at the goal when it follows again.
        for follower in &mut self.followers {
            if follower.creature.is_valid() && !follows(world, follower.creature) {
                follower.spot = follower.goal;
            }
        }
    }

    /// How new the place of a companion on the trail is. The newest has the largest number.
    fn age(&self, number: usize) -> i64 {
        let Follower { creature, spot, .. } = &self.followers[number];
        match spot.next {
            _ if !creature.is_valid() => -1,
            next if self.head > next => i64::from(next + LENGTH),
            next => i64::from(next),
        }
    }

    /// The number of the companion who is behind the other. Without a second one it is the missing one, by a slip of the
    /// original (K1 0x00634da0).
    fn farthest(&self) -> usize {
        usize::from(self.age(0) >= self.age(1))
    }

    /// The number of the companion who is before the other (K1 0x00634d40).
    fn nearest(&self) -> usize {
        usize::from(self.age(0) <= self.age(1))
    }

    /// Moves the goals to their distances behind the leader (K1 0x006359c0).
    fn set_goals(&mut self, content: &Content) {
        let range = follow_range(content);
        for (number, distance) in [range - 1.0, range + 1.0].into_iter().enumerate() {
            let limit = self.followers[number].spot.next;
            if let Some(goal) = self.behind(distance, Some(limit)) {
                self.followers[number].goal = goal;
            }
        }
    }

    /// A place on the trail so far behind the leader, but not behind the point with the number `limit` (K1 0x006350f0).
    fn behind(&self, mut distance: f32, limit: Option<u32>) -> Option<Spot> {
        if self.count < 3 {
            return None;
        }
        let mut next = before(self.head);
        let mut place = self.point(next).place;
        for _ in 0..=self.count {
            if limit == Some(next) {
                return Some(Spot { place, next });
            }
            let older = self.point(before(next)).place;
            let length = place.distance(older);
            if length >= distance {
                let way = (older - place).try_normalize().unwrap_or(Vec3::X);
                return Some(Spot { place: place + way * distance, next });
            }
            distance -= length;
            (place, next) = (older, before(next));
        }
        None
    }

    /// When the leader comes back towards his companions, they turn around and change sides instead of walking past him
    /// (K1 0x00636840).
    fn turn_back(&mut self, content: &Content) -> bool {
        let ahead = Vec2::from_angle(self.point(before(self.head)).bearing);
        if self.followers[self.nearest()].facing.dot(ahead) >= 0.0 {
            return false;
        }
        self.set_goals(content);
        for follower in &mut self.followers {
            let is_on_its_own = matches!(
                follower.stage,
                Stage::New | Stage::Lost | Stage::Idle | Stage::Waits(Lane::Beside | Lane::OnTrail)
            );
            if follower.creature.is_valid() && !is_on_its_own {
                follower.spot = follower.goal;
                follower.stage = Stage::Goes(Lane::ToSide);
            }
        }
        self.is_mirrored = !self.is_mirrored;
        true
    }

    /// Makes the trail before the companions shorter where one can go straight, and sets a point every metre there
    /// (K1 0x00635af0). Where two points don't see each other, the original forgets that it has gone to the second one, and
    /// its trail can go back from there.
    fn straighten(&mut self, world: &World, content: &Content, terrain: &Terrain<'_>, leader: &Walker) {
        const MOST: usize = 200;
        let start = self.followers[self.nearest()].spot.next % LENGTH;
        let last = before(self.head);
        let way = |from: Vec3, to: Vec3| {
            if from.distance_squared(to) <= 0.000_01 {
                Way::Clear
            } else {
                way_between(world, terrain, leader, from, to)
            }
        };
        let mut places = vec![self.point(start).place];
        let (mut seen, mut next) = (after(start), after(start));
        let mut here = places[0];
        while next != last && last != start && places.len() < MOST {
            let way = way(here, self.point(next).place);
            if way == Way::Clear {
                seen = next;
                next = after(next);
                continue;
            }
            // From here one doesn't see it any more, but from the last one that one saw.
            let turn = self.point(seen).place;
            if turn == here {
                here = self.point(next).place;
                (seen, next) = (next, after(next));
            } else {
                here = turn;
            }
            places.push(here);
            if way == Way::Gap {
                break;
            }
        }
        if places.len() < MOST {
            let end = self.point(next).place;
            if way(here, end) != Way::Clear {
                places.push(self.point(seen).place);
            }
            places.push(end);
        }

        self.head = start;
        let mut here = places[0];
        let mut places = places.into_iter().peekable();
        while let Some(place) = places.peek().copied() {
            let way = place - here;
            let to = if way.length_squared() <= 1.0 {
                places.next();
                place
            } else {
                here + way.normalize()
            };
            let step = (to - here).truncate();
            let bearing = if way == Vec3::ZERO { self.point(self.head).bearing } else { step.to_angle() };
            self.add(Point { place: to, bearing });
            here = to;
        }
        self.set_goals(content);
    }

    /// The place beside a spot of the trail where a companion walks.
    fn beside(&self, number: usize, place: Vec3, bearing: f32) -> Vec3 {
        let mut side = SIDES[number];
        if self.is_mirrored {
            side.x = -side.x;
        }
        let ahead = Vec2::from_angle(bearing);
        place + (ahead * side.y - ahead.perp() * side.x).extend(0.0)
    }

    /// Goes a length along the trail, at most to the goal (K1 0x00634e80).
    fn go(&self, number: usize, length: f32) -> Spot {
        let Follower { spot, goal, .. } = self.followers[number];
        if length <= 0.0 {
            return spot;
        }
        if length * length >= goal.place.distance_squared(spot.place) {
            return goal;
        }
        let Spot { mut place, mut next } = spot;
        let mut left = length;
        while left > 0.0 && next != before(self.head) {
            let to = self.point(next).place;
            let distance = place.distance(to);
            if left < distance {
                return Spot { place: place + (to - place) * (left / distance), next };
            }
            left -= distance;
            (place, next) = (to, after(next));
        }
        Spot { place, next }
    }

    /// Whether the goal of a companion lies ahead of it (K1 0x00512a60).
    fn is_goal_ahead(&self, number: usize) -> bool {
        let Follower { spot, goal, .. } = self.followers[number];
        if spot.next == goal.next {
            let next = self.point(spot.next).place;
            return spot.next != self.head && next.distance_squared(goal.place) < next.distance_squared(spot.place);
        }
        let between = |number: u32| (number + LENGTH - spot.next) % LENGTH;
        spot.next != self.head && between(goal.next) < between(self.head)
    }
}

/// What is in somebody's way from one place to another but other members of the party.
fn way_between(world: &World, terrain: &Terrain<'_>, walker: &Walker, from: Vec3, to: Vec3) -> Way {
    terrain.way_past(walker, from.truncate(), to.truncate(), |id| world.party.contains(id))
}

/// A companion that follows, in one step.
struct Step<'a, 'c> {
    world: &'a World,
    terrain: &'a Terrain<'c>,
    walker: &'a Walker,
    trail: &'a mut Trail,
    number: usize,
    /// How far it can still go in this step.
    stride: f32,
    /// The door that is in its way.
    door: Option<ObjectId>,
}

impl Step<'_, '_> {
    fn follower(&mut self) -> &mut Follower {
        &mut self.trail.followers[self.number]
    }

    fn way(&self, from: Vec3, to: Vec3, radius: f32) -> Way {
        self.terrain.way(self.walker, from.truncate(), to.truncate(), radius)
    }

    /// Its way with a body a bit narrower than it is. It squeezes through beside the trail.
    fn narrow_way(&self, from: Vec3, to: Vec3) -> Way {
        self.way(from, to, self.walker.body.radius - 0.1)
    }

    fn work(&mut self, own: Vec3) -> Turn {
        let stage = self.follower().stage;
        match stage {
            Stage::New => {
                let follower = self.follower();
                (follower.place, follower.stage) = (own, Stage::Idle);
                Turn::More
            }
            Stage::Idle => self.wait_for_trail(own),
            Stage::Lost => Turn::Done,
            Stage::Goes(Lane::Beside) => self.go_beside(),
            Stage::Goes(Lane::ToTrail) => self.go_to_trail(),
            Stage::Goes(Lane::OnTrail) => self.go_on_trail(own),
            Stage::Goes(Lane::ToSide) => self.go_to_side(),
            Stage::Waits(lane) => {
                self.follower().tries = 0;
                if !self.trail.is_goal_ahead(self.number) {
                    return Turn::Done;
                }
                self.follower().stage = Stage::Goes(lane);
                Turn::More
            }
            Stage::Stuck => self.skip(),
        }
    }

    /// Begins to follow once there is a trail: beside it, on it, or on a way of its own (K1 0x005127d0).
    fn wait_for_trail(&mut self, own: Vec3) -> Turn {
        if self.trail.count < 5 {
            return Turn::Done;
        }
        let Some(spot) = self.trail.behind(BEHIND[self.number], None) else { return Turn::Done };
        let leader = self.world.objects.get(self.world.party.leader()).map(Object::position);
        let follower = self.follower();
        (follower.spot, follower.goal) = (spot, spot);
        if follower.waits && leader.is_some_and(|leader| leader.distance_squared(own) < AWAY) {
            return Turn::Done;
        }
        follower.waits = false;
        let place = follower.place;
        let side = self.trail.beside(self.number, spot.place, self.trail.point(spot.next).bearing);
        if self.narrow_way(place, side) == Way::Clear {
            self.follower().stage = Stage::Goes(Lane::ToSide);
            return Turn::Done;
        }
        if self.narrow_way(place, spot.place) == Way::Clear {
            self.follower().stage = Stage::Goes(Lane::ToTrail);
            return Turn::Done;
        }
        self.follower().stage = Stage::Lost;
        Turn::More
    }

    /// Goes on beside the trail: as far along the line of the places beside its points as on the trail (K1 0x00511290).
    fn go_beside(&mut self) -> Turn {
        let to = self.trail.go(self.number, self.stride);
        let (next, last) = (self.trail.point(to.next), self.trail.point(before(to.next)));
        let sides = [last, next].map(|point| self.trail.beside(self.number, point.place, point.bearing));
        let whole = next.place.distance(last.place);
        let share = if whole > 0.0 { to.place.distance(last.place) / whole } else { 0.0 };
        let side = sides[0] + (sides[1] - sides[0]) * share;
        let side = self.terrain.on_floor(side.truncate());
        let radius = self.walker.body.radius;
        let from = self.follower().place;
        let is_beside = way_between(self.world, self.terrain, self.walker, side, to.place) == Way::Clear;
        if self.way(from, side, radius) != Way::Clear || !is_beside {
            self.follower().stage = Stage::Goes(Lane::ToTrail);
            return Turn::More;
        }
        let follower = self.follower();
        (follower.place, follower.spot, follower.tries) = (side, to, 0);
        Turn::Done
    }

    /// Goes straight to its place on the trail, a bit slower (K1 0x00511860).
    fn go_to_trail(&mut self) -> Turn {
        let Follower { place, spot, .. } = *self.follower();
        let (to, stage, turn) = self.head_for(place, spot.place, Lane::ToTrail, Lane::OnTrail);
        match self.narrow_way(place, to) {
            Way::Clear => {
                let follower = self.follower();
                (follower.place, follower.stage, follower.on_trail) = (to, stage, 0.0);
                turn
            }
            Way::Creature(id) if !self.world.party.contains(id) => {
                self.follower().stage = Stage::Stuck;
                Turn::Done
            }
            way => {
                self.note_door(way);
                Turn::Done
            }
        }
    }

    /// Goes along the trail. After three seconds it looks whether there is room beside the next five metres (K1 0x00511b60).
    fn go_on_trail(&mut self, own: Vec3) -> Turn {
        let mut to = self.trail.go(self.number, self.stride);
        let spot = self.follower().spot;
        self.follower().on_trail += STEP;
        let mut way = self.narrow_way(spot.place, to.place);
        if let Way::Creature(id) = way {
            if self.world.party.contains(id) {
                return Turn::Done;
            }
            // Perhaps it only cuts the corner too much.
            if spot.next != to.next {
                let corner = self.trail.point(spot.next).place;
                let skips = corner == own && spot.next < to.next;
                let next = if skips { after(spot.next) } else { spot.next };
                to = Spot { place: self.trail.point(next).place, next };
            }
            way = self.narrow_way(spot.place, to.place);
        }
        match way {
            Way::Clear => {}
            Way::Creature(id) => {
                if !self.world.party.contains(id) {
                    self.follower().stage = Stage::Stuck;
                }
                return Turn::Done;
            }
            way => {
                self.stride = 0.0;
                self.note_door(way);
                return Turn::Done;
            }
        }
        let follower = self.follower();
        (follower.place, follower.spot, follower.tries) = (to.place, to, 0);
        if follower.on_trail >= 3.0 && self.has_room_beside() {
            self.follower().stage = Stage::Goes(Lane::ToSide);
        }
        Turn::Done
    }

    /// Whether the next five metres beside the trail are free, or as many as there are up to the goal.
    fn has_room_beside(&self) -> bool {
        const AHEAD: f32 = 5.0;
        let Follower { spot, goal, .. } = self.trail.followers[self.number];
        let radius = self.walker.body.radius;
        let beside = |place: Vec3, number: u32| self.trail.beside(self.number, place, self.trail.point(number).bearing);
        let mut here = beside(spot.place, spot.next);
        if self.way(spot.place, here, radius) != Way::Clear {
            return false;
        }
        let (mut length, mut next) = (0.0, spot.next);
        while length <= AHEAD {
            let is_last = next == goal.next;
            let to = if is_last {
                let end = beside(goal.place, next);
                here + (end - here).try_normalize().unwrap_or(Vec3::X) * (AHEAD - length)
            } else {
                beside(self.trail.point(next).place, next)
            };
            if here == to || self.way(here, to, radius) != Way::Clear {
                return false;
            }
            if is_last {
                break;
            }
            length += here.distance(to);
            (here, next) = (to, after(next));
        }
        true
    }

    /// Goes from the trail to its place beside it, a bit slower (K1 0x00512430).
    fn go_to_side(&mut self) -> Turn {
        let Follower { place, spot, .. } = *self.follower();
        let side = self.trail.beside(self.number, spot.place, self.trail.point(spot.next).bearing);
        let (to, stage, turn) = self.head_for(place, side, Lane::ToSide, Lane::Beside);
        if self.narrow_way(place, to) == Way::Clear {
            let follower = self.follower();
            (follower.place, follower.stage) = (to, stage);
            return turn;
        }
        match self.narrow_way(place, spot.place) {
            Way::Clear => {
                self.follower().stage = Stage::Goes(Lane::ToTrail);
                Turn::More
            }
            Way::Creature(id) if self.world.party.contains(id) => Turn::Done,
            _ => {
                self.follower().stage = Stage::Stuck;
                Turn::Done
            }
        }
    }

    /// A stride straight to a place, with 0.7 of its length. When that is enough, it goes on in another way with the rest.
    fn head_for(&mut self, from: Vec3, to: Vec3, now: Lane, then: Lane) -> (Vec3, Stage, Turn) {
        const SHARE: f32 = 0.7;
        let (way, length) = (to - from, self.stride * SHARE);
        let distance = way.length();
        if distance > length {
            self.stride = 0.0;
            return (from + way * (length / distance), Stage::Goes(now), Turn::Done);
        }
        self.stride -= distance / SHARE;
        (to, Stage::Goes(then), Turn::More)
    }

    /// Appears at the next point of the trail where it can stand (K1 0x00512de0).
    fn skip(&mut self) -> Turn {
        self.follower().tries = 0;
        let mut next = after(self.follower().spot.next);
        while next != self.trail.head {
            let place = self.trail.point(next).place;
            if self.terrain.can_stand(self.walker, place) {
                self.stride = 0.0;
                let follower = self.follower();
                follower.spot = Spot { place, next };
                (follower.place, follower.stage) = (place, Stage::Goes(Lane::ToTrail));
                break;
            }
            next = after(next);
        }
        Turn::Done
    }

    fn note_door(&mut self, way: Way) {
        if let Way::Thing(id) = way {
            self.door = Some(id);
        }
    }
}

/// The number of a companion in the party, 0 or 1.
fn number_of(world: &World, id: ObjectId) -> Option<usize> {
    companions(world).position(|companion| companion == id)
}

/// Lets a companion follow the leader for one step (K1 0x0051c360).
pub(super) fn follow(ctx: &mut Ctx<'_>, terrain: &mut Terrain<'_>, id: ObjectId) {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(number) = number_of(world, id) else { return };
    let Some(walker) = Walker::new(world, content, id, ObjectId::INVALID) else { return };
    let Some(own) = world.objects.get(id).map(Object::position) else { return };
    let mut trail = std::mem::take(&mut world.trail);
    if trail.points.is_empty() {
        world.trail = trail;
        return;
    }
    let follower = &mut trail.followers[number];
    if follower.leader_at.take().is_some() {
        follower.place = own;
    }
    let rate = rate(world, content, id, follower);
    let left = follower.goal.place.distance_squared(follower.spot.place);
    let stride = rate * hurry(left) * STEP;
    let mut step = Step { world, terrain, walker: &walker, trail: &mut trail, number, stride, door: None };
    while step.stride >= 0.0 {
        step.follower().tries += 1;
        let turn = step.work(own);
        let follower = step.follower();
        if follower.tries > 50 {
            (follower.stage, follower.tries) = (Stage::New, 0);
        }
        if turn == Turn::Done || follower.stage == Stage::Lost {
            break;
        }
    }
    let door = step.door;
    if let Some(door) = door {
        world.events.signal(world.clock.now(), door, id, Signal::Blocked(door));
    }
    if trail.followers[number].stage == Stage::Lost {
        go_alone(world, terrain, content, &walker, &mut trail, number);
    }
    let to = settle(terrain, &walker, own, &mut trail.followers[number]);
    if let Some(to) = to {
        trigger::walk(world, id, to);
        terrain.set_position(id, to);
    }
    let follower = &mut trail.followers[number];
    let way = to.map_or(Vec2::ZERO, |to| (to - own).truncate());
    if way != Vec2::ZERO {
        (follower.facing, follower.tries) = (way.normalize(), 0);
        if let Some(object) = world.objects.get_mut(id) {
            object.orientation = follower.facing.extend(0.0);
        }
        animation::look_at(world, id, None, WATCHES);
    } else if let Some((leader, point)) = leader(world) {
        let to_him = (point.place - own).normalize_or_zero();
        if !can_look(world, content, id, to_him) {
            follower.facing = to_him.truncate();
        }
        animation::look_at(world, id, Some(leader), WATCHES);
    }
    let was_moving = follower.speed > 0.0;
    let speed = (follower.speed + way.length() / STEP) * 0.5;
    follower.speed = if way == Vec2::ZERO || speed < 0.01 { 0.0 } else { speed.min(rate) };
    let speed = follower.speed;
    world.trail = trail;
    if speed > 0.0 {
        let animation = super::steer::animation_at(speed, walker.body.drive.top_speed);
        animation::set(world, content, id, animation, 1.0);
    } else if was_moving {
        animation::set(world, content, id, Animation::PAUSE, 1.0);
    }
}

/// Whether somebody is in front of a companion as far as its head can turn, or as far behind it: only then it doesn't count
/// as facing him (K1 0x0051c360, 0x0060e250).
fn can_look(world: &World, content: &Content, id: ObjectId, direction: Vec3) -> bool {
    /// How far heads turn when the table doesn't say it, in radians.
    const USUAL: f32 = 40.0 * std::f32::consts::PI / 180.0;
    let Some(object) = world.objects.get(id) else { return false };
    let look = object.creature().and_then(|creature| content.looks().creature(creature.appearance));
    let angle = look.and_then(|look| look.arcs).map_or(USUAL, |[sideways, _]| sideways);
    object.orientation.dot(direction).abs() >= angle.cos()
}

/// How fast a companion goes when it neither hurries nor takes its time, in metres per second.
fn rate(world: &World, content: &Content, id: ObjectId, follower: &Follower) -> f32 {
    let speed = |gait: Gait| world.objects.get(id).map_or(0.0, |object| walk::speed(content, object, gait));
    let leader = world.control.speed();
    let left = follower.goal.place.distance_squared(follower.spot.place);
    if left >= 16.0 || follower.goal.place.distance_squared(follower.place) >= 100.0 {
        return if leader > 0.1 { leader.max(speed(Gait::Run)) } else { speed(Gait::Run) };
    }
    if leader > 0.1 {
        leader
    } else if left < 0.001 {
        speed(Gait::Run) * 0.6
    } else {
        (speed(Gait::Walk) * 0.9).max(follower.speed)
    }
}

/// How much faster or slower a companion goes, by the square of the way that is left.
fn hurry(left: f32) -> f32 {
    match left {
        left if left <= 1.0 => 0.9,
        left if left <= 225.0 => 1.2,
        _ => 1.5,
    }
}

/// Where the body goes that should be at the companion's place: half of the way there, or all of it when that is little.
fn settle(terrain: &Terrain<'_>, walker: &Walker, own: Vec3, follower: &mut Follower) -> Option<Vec3> {
    let place = follower.place;
    let is_clear = terrain.is_clear(walker, place.truncate(), own.truncate());
    if own.distance_squared(place) < 0.001 {
        return is_clear.then_some(place);
    }
    if is_clear {
        return Some(terrain.on_floor(own.truncate().lerp(place.truncate(), 0.5)));
    }
    if terrain.can_stand(walker, place) {
        return Some(place);
    }
    follower.tries += 1;
    None
}

/// Sends a companion to its goal on a way of its own (K1 0x0051ac10).
fn go_alone(
    world: &mut World,
    terrain: &Terrain<'_>,
    content: &Content,
    walker: &Walker,
    trail: &mut Trail,
    number: usize,
) {
    trail.set_goals(content);
    let (place, stage) = goal_for_walk(terrain, walker, trail, number);
    let leader = world.objects.get(world.party.leader()).map(Object::position);
    let follower = &mut trail.followers[number];
    (follower.spot, follower.stage) = (follower.goal, stage);
    follower.leader_at = leader.or(Some(place));
    let Some(object) = world.objects.get_mut(walker.id) else { return };
    object.tasks.help_first(Task::Move(Order::BeThere { place, range: 0.5 }));
    object.tasks.help_first(Task::Walk(Walk::to(place).at(Gait::Run).for_at_most(30_000)));
}

/// Where a companion goes on its own: beside its goal, or somewhere near it when there is no room, and how it goes on from
/// there.
fn goal_for_walk(terrain: &Terrain<'_>, walker: &Walker, trail: &Trail, number: usize) -> (Vec3, Stage) {
    let goal = trail.followers[number].goal;
    let side = trail.beside(number, goal.place, trail.point(goal.next).bearing);
    let side = terrain.on_floor(side.truncate());
    if terrain.can_stand(walker, side) {
        return (side, Stage::Waits(Lane::Beside));
    }
    let near = terrain.safe_place(walker, goal.place, 3.0, Line::Any).unwrap_or(goal.place);
    (near, Stage::Waits(Lane::OnTrail))
}

/// A companion has come to the end of its own way, or not (K1 0x00510ab0).
pub(super) fn check_place(world: &mut World, id: ObjectId, place: Vec3, range: f32) {
    let Some(own) = world.objects.get(id).map(Object::position) else { return };
    let Some(number) = number_of(world, id) else { return };
    if own.distance(place) > range + 0.01 {
        world.trail.followers[number].stage = Stage::Idle;
    }
}

/// How fast somebody walks who is on a way of its own back to the leader. For everybody else the speed stays (K1 0x0051d9c0).
pub(super) fn speed_of_return(world: &World, content: &Content, id: ObjectId, speed: f32) -> f32 {
    let Some(number) = number_of(world, id).filter(|_| follows(world, id)) else { return speed };
    let Follower { goal, spot, .. } = world.trail.followers[number];
    let left = goal.place.distance_squared(spot.place);
    if left < 0.001 {
        return speed * hurry(left);
    }
    let run = world.objects.get(id).map_or(0.0, |object| walk::speed(content, object, Gait::Run));
    world.control.speed().max(run) * hurry(left)
}

/// Where a walk back to the leader leads from now on. As soon as he is seven metres from where he was when the companion set
/// out, that changes with every step (K1 0x0051d9c0).
pub(super) fn goal_of_return(
    world: &mut World,
    content: &Content,
    terrain: &Terrain<'_>,
    walker: &Walker,
) -> Option<Vec3> {
    let number = number_of(world, walker.id)?;
    let own = world.objects.get(walker.id)?.position();
    let (_, leader) = leader(world)?;
    let is_following = follows(world, walker.id);
    let trail = &mut world.trail;
    trail.followers[number].place = own;
    if !is_following || trail.followers[number].leader_at?.distance_squared(leader.place) < AWAY {
        return None;
    }
    trail.set_goals(content);
    let follower = &mut trail.followers[number];
    follower.spot = follower.goal;
    let (spot, stage) = (follower.spot, follower.stage);
    let place = match stage {
        Stage::Waits(Lane::Beside) => {
            let side = trail.beside(number, spot.place, trail.point(spot.next).bearing);
            terrain.on_floor(side.truncate())
        }
        Stage::Waits(Lane::OnTrail) => spot.place,
        _ => return None,
    };
    terrain.can_stand(walker, place).then_some(place)
}
