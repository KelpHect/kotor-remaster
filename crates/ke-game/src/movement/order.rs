//! The other tasks of this family: getting near something, jumping, getting away and walking about.

use std::f32::consts::FRAC_PI_4;

use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use super::follow;
use super::terrain::{Line, Terrain, Walker};
use super::walk::{Gait, Search, Walk};
use crate::combat;
use crate::content::Content;
use crate::door::Leaf;
use crate::object::reach::{self, Reach};
use crate::object::{Object, ObjectType, Solid};
use crate::party::puppets;
use crate::script::Ctx;
use crate::task::{self, Progress, Task};
use crate::trigger;
use crate::turn::Level;
use crate::world::World;

/// Something a creature does to get somewhere, besides a plain [`Walk`].
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MovementOrder")]
pub enum Order {
    /// Go to an object until it is near enough, however often that takes.
    Approach {
        /// The object.
        object: ObjectId,
        /// How it goes there.
        gait: Gait,
        /// How near is near enough, in metres.
        range: f32,
    },
    /// Appear somewhere else.
    Jump {
        /// Where.
        to: Target,
        /// Whether the way to the place where it can stand has to be free.
        line: Line,
    },
    /// Get away from something.
    Flee {
        /// From what.
        from: Target,
        /// How it goes.
        gait: Gait,
        /// How far, in metres.
        range: f32,
        /// How many times more it looks for a way.
        tries: u32,
    },
    /// Walk about around a place, again and again.
    Wander {
        /// The place.
        around: Vec3,
    },
    /// Turn to a place.
    FacePlace(Vec3),
    /// Follow the leader of the party, for as long as nothing else has to be done.
    FollowLeader,
    /// Go after an object whenever it is farther away than this many metres.
    Follow {
        /// The object.
        object: ObjectId,
        /// How far.
        range: f32,
    },
    /// K2: a puppet does the same with the one it belongs to.
    FollowOwner {
        /// How far.
        range: f32,
    },
    /// Look whether a companion has come to a place on its way back to the leader.
    BeThere {
        /// The place.
        place: Vec3,
        /// How near is near enough, in metres.
        range: f32,
    },
}

/// What an order is about.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub enum Target {
    /// An object, wherever it is by then.
    Object(ObjectId),
    /// A place, and the direction to look in there.
    Place(Vec3, Vec3),
}

impl Order {
    /// The number of the action that scripts take it for, if they know it (K1 0x0057a2b0).
    pub(crate) fn action(&self) -> Option<i32> {
        match self {
            Self::FollowLeader => Some(38),
            Self::Follow { .. } => Some(35),
            Self::FollowOwner { .. } => Some(43),
            _ => None,
        }
    }
}

/// How far a place where a creature can stand may be from where it wants to appear, in metres (K1 0x0051d600).
const JUMP_REACH: f32 = 20.0;

/// Works on an order in the turn of the creature.
pub(crate) fn obey(ctx: &mut Ctx<'_>, id: ObjectId, order: &mut Order) -> Progress {
    let (world, content) = (&mut *ctx.world, ctx.content);
    if combat::is_out(world, id) {
        return Progress::Over;
    }
    match *order {
        Order::Approach { object, gait, range } => approach(world, content, id, (object, gait, range)),
        Order::Jump { to, line } => {
            jump(world, content, id, to, line);
            return Progress::Last;
        }
        Order::Flee { .. } => flee(world, content, id, order),
        Order::Wander { around } => wander(world, content, id, around),
        Order::FacePlace(place) => super::face_place(world, id, place),
        // It moves on with those who walk. Whoever leads has nobody to follow, but knows that only in an area (K1 0x00511130).
        Order::FollowLeader
            if world.party.contains(id) && (world.party.leader() != id || !world.objects.placed().contains(&id)) =>
        {
            return Progress::Going;
        }
        Order::FollowLeader => {}
        Order::Follow { object, range } => return go_after(world, id, object, range, order),
        Order::FollowOwner { range } => {
            let owner = puppets::owner(world, id);
            // Without one it waits.
            return if owner.is_valid() { go_after(world, id, owner, range, order) } else { Progress::Going };
        }
        Order::BeThere { place, range } => follow::check_place(world, id, place, range),
    }
    Progress::Over
}

/// Puts a walk before an order. The creature waits a moment before it sets out, the one that the player steers a shorter one
/// (K1 0x004eb5a0).
fn walk_first(world: &mut World, id: ObjectId, order: Order, walk: Walk) {
    let wait = if world.party.leader() == id { 100 } else { 300 };
    let Some(object) = world.objects.get_mut(id) else { return };
    object.tasks.push_front(Task::Move(order));
    object.tasks.push_front(Task::Walk(walk));
    object.tasks.push_front(Task::Wait(wait));
}

/// Sends a creature on when it isn't near enough to an object yet (K1 0x005103b0).
fn approach(world: &mut World, content: &Content, id: ObjectId, (object, gait, range): (ObjectId, Gait, f32)) {
    if !world.objects.placed().contains(&object) {
        return;
    }
    let Some(reach) = Reach::of(world, content, id, object) else { return };
    if reach::is_there(world, content, id, object, (range - reach.range).max(0.0)) {
        return;
    }
    let walk = Walk::to(reach.place).toward(object).at(gait).within(range).on_use_point();
    walk_first(world, id, Order::Approach { object, gait, range }, walk);
}

/// Follows an object, and has `order` as its next task again after each walk (K2 0x005bf940). `ActionForceFollowObject` lets
/// a creature follow the party in both games, whomever the script names (K1 0x005132e0). No script of the games uses that.
fn go_after(world: &mut World, id: ObjectId, object: ObjectId, range: f32, order: &Order) -> Progress {
    let place = |id: ObjectId| world.objects.get(id).map(Object::position);
    let (Some(from), Some(to)) = (place(id), place(object)) else { return Progress::Over };
    if from.truncate().distance(to.truncate()) < range {
        return Progress::Going;
    }
    if let Some(follower) = world.objects.get_mut(id) {
        follower.tasks.push(Task::Walk(Walk::to(to).toward(object).at(Gait::Run).within(range)));
        follower.tasks.push_along(Task::Move(order.clone()));
    }
    Progress::Last
}

/// Puts a creature somewhere else, to a place near it where it can stand. When there is none, it stays (K1 0x0051d600,
/// 0x0051d110).
fn jump(world: &mut World, content: &Content, id: ObjectId, to: Target, line: Line) {
    let Some(walker) = Walker::of(world, content, id) else { return };
    let (goal, direction) = match to {
        Target::Place(place, direction) => (place, direction),
        Target::Object(object) => {
            let Some(object) = world.objects.get(object) else { return };
            match object.object_type() {
                ObjectType::Waypoint => (object.position(), object.orientation),
                ObjectType::Door => before_door(content, object, walker.body.space),
                // The original means to look at the object from where that stands, which is no direction at all.
                _ => (object.position(), Vec3::X),
            }
        }
    };
    let Some(place) = Terrain::new(world, content).safe_place(&walker, goal, JUMP_REACH, line) else { return };
    trigger::jump(world, id, place);
    if let Some(object) = world.objects.get_mut(id) {
        object.orientation = direction.truncate().try_normalize().unwrap_or(Vec2::X).extend(0.0);
    }
    if world.party.leader() == id {
        follow::begin_trail(world, content);
    } else {
        follow::begin_anew(world, id);
    }
}

/// Where somebody appears who jumps to a door: behind it, looking away from it.
fn before_door(content: &Content, door: &Object, space: f32) -> (Vec3, Vec3) {
    let behind = door.position() - door.orientation;
    let points = Solid::of_door(door, Leaf::Closed, content).map(|solid| solid.use_points());
    let nearest = points.and_then(|points| {
        points.into_iter().min_by(|a, b| a.distance_squared(behind).total_cmp(&b.distance_squared(behind)))
    });
    let place = nearest.unwrap_or(door.position()) - door.orientation * (space * 2.0);
    (place, place - door.position())
}

/// Sends a creature on that isn't far enough away yet (K1 0x005155b0, 0x0050fd50).
fn flee(world: &mut World, content: &Content, id: ObjectId, order: &Order) {
    let Order::Flee { from, gait, range, tries } = *order else { return };
    let threat = match from {
        Target::Place(place, _) => place,
        Target::Object(threat) => {
            let Some(object) = world.objects.get(threat).filter(|_| world.objects.placed().contains(&threat)) else {
                return;
            };
            let place = object.position();
            // It is enough to run away from something once.
            let is_same = |task: &Task| matches!(task, Task::Move(Order::Flee { from: other, .. }) if *other == from);
            if let Some(object) = world.objects.get_mut(id) {
                object.tasks.retain(|task| !is_same(task));
            }
            place
        }
    };
    let Some(place) = world.objects.get(id).map(Object::position) else { return };
    if place.distance_squared(threat) > range * range || tries == 0 {
        return;
    }
    let Some(walk) = walk_away(world, content, id, threat, range) else { return };
    walk_first(world, id, Order::Flee { from, gait, range, tries: tries - 1 }, walk.at(gait));
}

/// A walk away from a place.
pub(super) fn walk_away(world: &World, content: &Content, id: ObjectId, threat: Vec3, range: f32) -> Option<Walk> {
    let walker = Walker::new(world, content, id, ObjectId::INVALID)?;
    let from = world.objects.get(id)?.position();
    let terrain = Terrain::new(world, content);
    Some(Walk::to(away(&terrain, &walker, from, threat, range)).searching(Search::Straight))
}

/// The best place to get away from a threat: in one of eight directions, preferably the opposite one (K1 0x004bdf80).
fn away(terrain: &Terrain<'_>, walker: &Walker, from: Vec3, threat: Vec3, range: f32) -> Vec3 {
    /// How much a place counts, by how many eighths of a turn its direction is off the one to the threat.
    const WEIGHTS: [f32; 8] = [1.0, 4.0, 16.0, 64.0, 256.0, 64.0, 16.0, 4.0];
    let towards = (threat - from).try_normalize().unwrap_or(Vec3::X).truncate();
    let is_clear = |place: Vec3| terrain.is_clear(walker, from.truncate(), place.truncate());
    let mut best = (0.0, from);
    for (eighth, weight) in WEIGHTS.into_iter().enumerate() {
        let turn = Vec2::from_angle(eighth as f32 * -FRAC_PI_4);
        let way = ((towards * turn.x + towards.perp() * turn.y) * range).extend(0.0);
        let mut place = from + way;
        if threat.distance_squared(place) < range * range {
            place += way;
        }
        if !is_clear(place) {
            // The whole way first, then half of it, down to a two-hundredth.
            let shares = std::iter::successors(Some(1.0_f32), |share| Some(share * 0.5)).take(8);
            let Some(shorter) = shares.map(|share| from + way * share).find(|place| is_clear(*place)) else { continue };
            if threat.distance_squared(shorter) < threat.distance_squared(from) {
                continue;
            }
            place = shorter;
        }
        let worth = place.distance(threat) * weight;
        if worth >= best.0 {
            best = (worth, place);
        }
    }
    best.1
}

/// Lets a creature walk to some place around another one, wait there, and begin again. All its other tasks are gone. As long
/// as nobody of the party is in the area, it only waits (K1 0x00515ac0).
fn wander(world: &mut World, content: &Content, id: ObjectId, around: Vec3) {
    let is_idle = world.turns.level(id) == Some(Level::Idle);
    let walk = if is_idle { None } else { stroll(world, content, id, around) };
    task::clear(world, id);
    let Some(object) = world.objects.get_mut(id) else { return };
    object.tasks.push_front(Task::Move(Order::Wander { around }));
    object.tasks.push_front(Task::Wait(if is_idle { 15_000 } else { 3_000 }));
    if let Some(walk) = walk {
        object.tasks.push_front(Task::Walk(walk));
    }
}

/// A walk to a place up to seven metres to each side of another, or nearer.
fn stroll(world: &mut World, content: &Content, id: ObjectId, around: Vec3) -> Option<Walk> {
    let from = world.objects.get(id)?.position();
    let whole = random_offset(world, 7, 15) + around.truncate();
    let shortest = whole.distance(from.truncate()) * 0.3;
    let goal = open_place(world, content, id, whole, shortest)?;
    Some(Walk::to(goal).searching(Search::Straight))
}

/// A place somewhere around a creature to which it can go straight, at most so many metres to each side. When there is none,
/// it is where the creature stands (K2 0x0069a680).
pub(super) fn random_place(world: &mut World, content: &Content, id: ObjectId, range: i32) -> Vec3 {
    let Some(from) = world.objects.get(id).map(Object::position) else { return Vec3::ZERO };
    if range <= 0 {
        return from;
    }
    let goal = random_offset(world, range, range.saturating_mul(2)) + from.truncate();
    open_place(world, content, id, goal, 2.5).unwrap_or(from)
}

/// Whole metres to both sides: one of `count` numbers, of which the smallest is `-range`.
fn random_offset(world: &mut World, range: i32, count: i32) -> Vec2 {
    let mut draw = || (world.random.motions.draw() % count - range) as f32;
    let x = draw();
    Vec2::new(x, draw())
}

/// A place that a creature can go to straight, in the direction of another one. When something is in the way, it is nearer.
/// When it would be nearer than `shortest`, the search begins again in another direction.
fn open_place(world: &mut World, content: &Content, id: ObjectId, goal: Vec2, shortest: f32) -> Option<Vec3> {
    const TRIES: u32 = 21;
    let walker = Walker::new(world, content, id, ObjectId::INVALID)?;
    let from = world.objects.get(id)?.position();
    let terrain = Terrain::new(world, content);
    let is_clear = |goal: Vec2| terrain.is_clear(&walker, from.truncate(), goal);
    if is_clear(goal) {
        return Some(terrain.on_floor(goal));
    }
    // The original counts the height, too.
    let way = terrain.on_floor(goal) - from;
    let whole = way.length();
    let mut direction = way.try_normalize().unwrap_or(Vec3::X).truncate();
    let mut length = whole;
    for _ in 0..TRIES {
        length *= 0.75;
        if length < shortest {
            direction = match world.random.motions.draw() % 3 {
                0 => -direction,
                1 => direction.perp(),
                _ => -direction.perp(),
            };
            length = whole;
        }
        if length < 1.0 {
            return None;
        }
        let goal = from.truncate() + direction * length;
        if is_clear(goal) {
            return Some(terrain.on_floor(goal));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use ke_formats::Game;
    use ke_rules::Body;

    use super::*;

    #[test]
    fn one_gets_away_in_the_opposite_direction() {
        let world = World::new(1);
        let content = Content::new(Game::K1);
        let terrain = Terrain::new(&world, &content);
        let walker =
            Walker { id: ObjectId::INVALID, body: Body::default(), target: ObjectId::INVALID, is_alone: false };
        let place = away(&terrain, &walker, Vec3::X * 5.0, Vec3::ZERO, 10.0);
        assert!(place.distance(Vec3::X * 15.0) < 1e-4, "{place:?}");
    }
}
