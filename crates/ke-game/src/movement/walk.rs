//! Walks: the task, the way that was found for it, and the strides along that way.

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use super::detour::{self, Detour};
use super::follow;
use super::leap;
use super::plan::{Request, plan};
use super::terrain::{EYES, Line, Terrain, Walker};
use crate::animation::{self, Animation};
use crate::clock::Time;
use crate::content::Content;
use crate::door::{Door, Leaf};
use crate::event::Signal;
use crate::faction;
use crate::object::reach::{self, Reach};
use crate::object::{Object, ObjectType};
use crate::script::Ctx;
use crate::task::{Progress, Task};
use crate::trigger;
use crate::turn::Level;
use crate::world::World;

/// A walk to a place, as [`Task::Walk`] has it. `Walk::to(place)` walks there and stops exactly there; the other functions
/// change one thing each.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Walk {
    pub(crate) goal: Vec3,
    pub(crate) object: ObjectId,
    pub(crate) gait: Gait,
    pub(crate) range: f32,
    pub(crate) limit: Option<u64>,
    search: Search,
    ends_in_sight: bool,
    /// Whether the goal is the place from which one uses the object. Otherwise the creature looks for that.
    is_use_point: bool,
    is_to_attack: bool,
}

/// How a creature goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Gait {
    /// It walks.
    #[default]
    Walk,
    /// It runs.
    Run,
}

/// What a creature does when the straight way isn't free.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Search {
    /// It looks for a way around. When there is none it goes straight as far as it gets, except towards a wall.
    #[default]
    Around,
    /// It looks for a way around, and stays where it is when there is none.
    AroundOrStay,
    /// It goes straight as far as it gets.
    Straight,
}

/// A walk that is under way.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub(super) struct Route {
    /// What was asked for.
    walk: Walk,
    /// Where it leads now, which changes when it leads to a creature that moves.
    goal: Vec3,
    range: f32,
    /// When the creature is put there because the walk takes too long.
    deadline: Option<Time>,
    points: Vec<Vec2>,
    /// The number of the point it goes to next.
    next: u32,
    /// How often something was in the way.
    bumps: u32,
    /// Whether it goes on through other creatures.
    passes: bool,
    /// Where the goal was when the creature last looked, or the object when it walks to one.
    looked_at: Vec3,
    /// Whether it has to look again.
    is_old: bool,
}

/// What a creature finds when it looks for its way.
enum Look {
    /// A way.
    Found(Route),
    /// A closed door that leads to another module. The creature waits until somebody opens it.
    Shut,
    /// It is there already, or can't get any nearer.
    Over,
}

/// Where a stride ends.
struct Stride {
    to: Vec3,
    facing: Vec2,
    next: usize,
    /// Whether that is the end of the way.
    is_last: bool,
}

/// How long a step is, in seconds.
pub(super) const STEP: f32 = 1.0 / 60.0;
/// The slowest that a creature starts and ends a walk, as a share of its speed (K1 0x00512f10).
const SLOWEST: f32 = 0.1;

impl Walk {
    /// A walk to a place.
    pub fn to(goal: Vec3) -> Self {
        Self {
            goal,
            object: ObjectId::INVALID,
            gait: Gait::Walk,
            range: 0.0,
            limit: None,
            search: Search::Around,
            ends_in_sight: false,
            is_use_point: false,
            is_to_attack: false,
        }
    }

    /// At this gait.
    #[must_use]
    pub fn at(self, gait: Gait) -> Self {
        Self { gait, ..self }
    }

    /// Only as far as this many metres before the place.
    #[must_use]
    pub fn within(self, range: f32) -> Self {
        Self { range, ..self }
    }

    /// Because of an object that is there. The walk follows it when it is a creature that moves, and the object is not in
    /// the way.
    #[must_use]
    pub fn toward(self, object: ObjectId) -> Self {
        Self { object, ..self }
    }

    /// For at most this many milliseconds. Then the creature is put there.
    #[must_use]
    pub fn for_at_most(self, limit: u64) -> Self {
        Self { limit: Some(limit), ..self }
    }

    /// Looking for the way like this.
    #[must_use]
    pub fn searching(self, search: Search) -> Self {
        Self { search, ..self }
    }

    /// To attack the object. The walk ends 0.3 m outside of its range, and on the last metres the creature finds its way
    /// between others who are close together.
    #[must_use]
    pub fn to_attack(self) -> Self {
        Self { is_to_attack: true, ..self }
    }

    /// The place is the one from which one uses the object, and the range is to stay.
    #[must_use]
    pub(crate) fn on_use_point(self) -> Self {
        Self { is_use_point: true, ..self }
    }

    /// The way leads all the way to the place, but the walk ends as soon as it is near enough and the place is in sight.
    #[must_use]
    pub fn until_in_sight(self) -> Self {
        Self { ends_in_sight: true, ..self }
    }
}

impl Route {
    /// How long the way still is. The original takes the height of the creature above 0 for a part of it (K1 0x005111c0).
    fn left(&self, from: Vec3) -> f32 {
        let Some(points) = self.points.get(self.next as usize..) else { return 0.0 };
        let first = points.first().map_or(0.0, |point| from.distance(point.extend(0.0)));
        first + points.windows(2).map(|leg| leg[0].distance(leg[1])).sum::<f32>()
    }

    /// Leads to another goal from now on. When one doesn't see that from the last corner, the creature has to look again.
    fn bend(&mut self, goal: Vec3, from: Vec3, terrain: &Terrain<'_>, walker: &Walker) {
        self.goal = goal;
        let ahead = &mut self.points[self.next as usize..];
        let corner = ahead.iter().rev().nth(1).copied().unwrap_or(from.truncate());
        match ahead.last_mut().filter(|_| terrain.is_clear(walker, corner, goal.truncate())) {
            Some(end) => *end = goal.truncate(),
            None => self.is_old = true,
        }
    }
}

/// Works on a walk in the turn of the creature. It looks for a way, and from the next step on [`advance`] moves it
/// (K1 0x0051f4f0).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, walk: &Walk, begun: Time) -> Progress {
    let Some(creature) = ctx.world.objects.get(id).and_then(Object::creature) else { return Progress::Over };
    let route = creature.movement.route.as_ref().filter(|route| route.walk == *walk);
    if route.is_some_and(|route| !route.is_old) {
        return Progress::Going;
    }
    let goal = route.map_or(walk.goal, |route| route.goal);
    let look = look(ctx, id, walk, begun, goal);
    let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) else { return Progress::Over };
    let (route, progress) = match look {
        Look::Found(route) => {
            creature.movement.target = walk.object;
            (Some(route), Progress::Going)
        }
        Look::Shut => (None, Progress::Going),
        Look::Over => (None, Progress::Last),
    };
    creature.movement.route = route;
    progress
}

/// Looks where the walk leads now and how to get there.
fn look(ctx: &mut Ctx<'_>, id: ObjectId, walk: &Walk, begun: Time, mut goal: Vec3) -> Look {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(from) = world.objects.get(id).map(Object::position) else { return Look::Over };
    let Some(walker) = Walker::new(world, content, id, walk.object) else { return Look::Over };
    let terrain = Terrain::new(world, content);
    let mut range = walk.range;
    if from.distance_squared(goal) < range * range && !terrain.sees(from, goal, [ObjectId::INVALID; 2]) {
        range = 0.0;
    }
    let deadline = walk.limit.map(|limit| begun + limit);
    if deadline.is_some_and(|deadline| deadline <= world.clock.now()) {
        put_there(world, &terrain, &walker, goal);
        return Look::Over;
    }
    let mut looked_at = goal;
    if let Some(object) = world.objects.get(walk.object) {
        let object_at = object.position();
        looked_at = object_at;
        if object.object_type() == ObjectType::Creature {
            // A creature that has moved on is followed: to a place beside it when the old goal is no longer near it.
            let away = goal.distance_squared(object_at);
            let near = (from.distance(object_at) * 0.4).max(2.0);
            if away > near * near {
                let place = terrain.safe_place(&walker, object_at, 20.0, Line::Free).unwrap_or(object_at);
                if place.distance_squared(object_at) < away {
                    goal = place;
                }
            }
            let is_near = from.truncate().distance(object_at.truncate()) <= range + 0.1;
            if is_near && terrain.sees(from + EYES, object_at + EYES, [id, walk.object]) {
                return Look::Over;
            }
        }
        let is_thing = matches!(object.object_type(), ObjectType::Door | ObjectType::Placeable);
        match way_out(world, content, id, walk.object) {
            Some(WayOut::Open) => {
                world.events.signal(world.clock.now(), id, walk.object, Signal::Click(id));
                return Look::Over;
            }
            Some(WayOut::Shut) => {
                world.events.signal(world.clock.now(), walk.object, id, Signal::Blocked(walk.object));
                return Look::Shut;
            }
            // Things are used from a certain place, as near as they need it.
            None if is_thing && !walk.is_use_point => {
                if let Some(reach) = Reach::of(world, content, id, walk.object) {
                    (goal, range) = (reach.place, reach.range);
                }
            }
            None => {}
        }
    }
    if from.distance_squared(goal) <= 0.01 {
        if terrain.can_stand(&walker, goal) {
            trigger::walk(world, id, goal);
        }
        return Look::Over;
    }
    let request = Request {
        start: from,
        goal,
        range,
        is_to_goal: walk.ends_in_sight,
        search: walk.search,
        is_on_grid: walk.is_to_attack && from.distance_squared(goal) < 25.0,
        is_unwatched: world.turns.level(id) == Some(Level::Idle),
    };
    let find = |walker: &Walker| plan(&terrain, content.paths(), walker, &request);
    let has_bumped = world.objects.get(id).and_then(Object::creature).is_some_and(|it| it.movement.bumped.is_some());
    // The original comes the same way again and again, for as long as the others stand there. Somebody for whom a conversation
    // waits would keep the player in it for good, because nobody else moves then. So it goes through them.
    let is_awaited = world.dialogue.talk().is_some_and(|talk| talk.is_paused() && talk.owner() == id);
    let found = find(&walker).filter(|_| !(is_awaited && has_bumped));
    let passes = is_awaited && found.is_none();
    let found = if passes { find(&Walker { is_alone: true, ..walker }) } else { found };
    let Some(plan) = found else {
        if deadline.is_some() {
            trigger::jump(world, id, goal);
        }
        return Look::Over;
    };
    if plan.start != from {
        trigger::jump(world, id, plan.start);
    }
    Look::Found(Route {
        walk: *walk,
        goal: plan.goal,
        range,
        deadline,
        points: plan.points,
        next: 0,
        bumps: 0,
        passes,
        looked_at,
        is_old: false,
    })
}

/// Puts a creature near a place, as jumps do (K1 0x004edba0).
fn put_there(world: &mut World, terrain: &Terrain<'_>, walker: &Walker, goal: Vec3) {
    if let Some(place) = terrain.safe_place(walker, goal, 20.0, Line::Free) {
        trigger::jump(world, walker.id, place);
    }
}

/// A door or trigger that leads to another module, for a creature that has come up to it.
enum WayOut {
    /// It can go through.
    Open,
    /// The door is shut.
    Shut,
}

/// Whether an object is a way out of the module that a creature has reached.
fn way_out(world: &World, content: &Content, creature: ObjectId, id: ObjectId) -> Option<WayOut> {
    let object = world.objects.get(id).filter(|object| object.passage().is_some())?;
    let from = world.objects.get(creature)?.position();
    if let Some(door) = object.door() {
        let state = if door.leaf() == Leaf::Closed { WayOut::Shut } else { WayOut::Open };
        return reach::is_there(world, content, creature, id, 0.0).then_some(state);
    }
    world.area.region(id)?.contains(from).then_some(WayOut::Open)
}

/// Moves everybody of a level on who is on the way (K1 0x0051d9c0).
pub(crate) fn advance(ctx: &mut Ctx<'_>, level: Level) {
    let world = &*ctx.world;
    let is_under_way = |id: &ObjectId| {
        world.objects.get(*id).is_some_and(|object| {
            object.creature().is_some_and(|creature| creature.movement.route.is_some())
                || follow::is_following(object)
                || leap::is_flying(object)
        })
    };
    let walkers: Vec<ObjectId> = world.turns.members(level).iter().copied().filter(is_under_way).collect();
    if walkers.is_empty() {
        return;
    }
    let mut terrain = Terrain::new(ctx.world, ctx.content);
    for id in walkers {
        if ctx.world.objects.get(id).is_some_and(leap::is_flying) {
            leap::fly(ctx.world, ctx.content, &mut terrain, id);
            continue;
        }
        if ctx.world.objects.get(id).is_some_and(follow::is_following) {
            follow::follow(ctx, &mut terrain, id);
            continue;
        }
        let Some(route) = take(ctx.world, id) else {
            // Somebody has taken the walk away from it.
            animation::set(ctx.world, ctx.content, id, Animation::PAUSE, 1.0);
            continue;
        };
        let route = go_on(ctx, &mut terrain, id, route);
        if route.is_none() {
            animation::set(ctx.world, ctx.content, id, Animation::PAUSE, 1.0);
        }
        put_back(ctx.world, id, route);
    }
}

/// Takes the way of a creature that is under way. When it is busy with something else by now, the way is forgotten.
fn take(world: &mut World, id: ObjectId) -> Option<Route> {
    let object = world.objects.get_mut(id)?;
    let route = object.creature_mut()?.movement.route.take()?;
    let is_first = |task: &Task| matches!(task, Task::Walk(walk) if *walk == route.walk);
    object.tasks.waiting().next().is_some_and(is_first).then_some(route)
}

/// Gives a creature its way back. Without one the walk is over, and in its next turn it goes on with something else. That
/// can be what the script for a blocked way has just told it to do: only a walk is taken away (K1 0x0051d9c0).
fn put_back(world: &mut World, id: ObjectId, route: Option<Route>) {
    let Some(object) = world.objects.get_mut(id) else { return };
    if route.is_none() && matches!(object.tasks.waiting().next(), Some(Task::Walk(_))) {
        object.tasks.end_first();
    }
    if let Some(creature) = object.creature_mut() {
        creature.movement.route = route;
    }
}

/// Moves a creature by one step. Gives back its way, unless the walk is over.
fn go_on<'a>(ctx: &mut Ctx<'a>, terrain: &mut Terrain<'a>, id: ObjectId, mut route: Route) -> Option<Route> {
    // One that can't move keeps its way until its turn, in which the walk fails.
    let Some(walker) = Walker::new(ctx.world, ctx.content, id, route.walk.object) else {
        return Some(Route { is_old: true, ..route });
    };
    let (world, content) = (&mut *ctx.world, ctx.content);
    if route.deadline.is_some_and(|deadline| deadline <= world.clock.now()) {
        put_there(world, terrain, &walker, route.goal);
        return None;
    }
    let object = world.objects.get(id)?;
    let (from, facing) = (object.position(), object.orientation.truncate());
    let gait = real_gait(object, route.walk.gait);
    let speed = speed(content, object, gait);
    if speed == 0.0 {
        return Some(route);
    }
    let speed = follow::speed_of_return(world, content, id, speed);
    if has_arrived(world, content, terrain, &walker, &route, from) {
        return None;
    }
    let before = world.objects.get(id)?.creature()?.movement.pace;
    let pace = pace(before, route.left(from), speed);
    let mean = (pace + before) * 0.5;
    let length = mean * speed * STEP;
    world.objects.get_mut(id)?.creature_mut()?.movement.pace = pace;

    let go = |length: f32| stride(terrain, &walker, &route, from, facing, length);
    let mut stride = go(length);
    if let Ok(Stride { to, .. }) = &stride
        && (to.z - from.z).abs() >= 0.001
    {
        // On a slope the way itself is as long as the stride.
        stride = go(length * length / length.hypot(to.z - from.z));
    }
    match stride {
        Ok(Stride { to, facing: ahead, next, is_last }) => {
            route.next = next as u32;
            trigger::walk(world, id, to);
            terrain.set_position(id, to);
            // A short way back is walked backwards (K1 0x00516630).
            let is_behind = gait == Gait::Walk
                && matches!(route.points[..], [_, end] if end.distance(from.truncate()) <= 2.0)
                && facing.dot(ahead) < -0.707;
            world.objects.get_mut(id)?.orientation = if is_behind { -ahead } else { ahead }.extend(0.0);
            let animation = match gait {
                Gait::Walk if is_behind => Animation::WALK_BACK,
                Gait::Walk => Animation::WALK,
                Gait::Run => Animation::RUN,
            };
            animation::set(world, content, id, animation, mean);
            if world.party.leader() == id {
                follow::leave_trail(world, content, terrain, &walker);
            }
            match way_out(world, content, id, route.walk.object) {
                Some(WayOut::Open) => {
                    world.events.signal(world.clock.now(), id, route.walk.object, Signal::Click(id));
                    return None;
                }
                // It goes on as far as it gets, and tries to open the door on the way.
                Some(WayOut::Shut) => {
                    world.events.signal(world.clock.now(), route.walk.object, id, Signal::Blocked(route.walk.object));
                }
                None => {}
            }
            // It looks again when the creature it walks to has moved two metres.
            let target = world.objects.get(route.walk.object).filter(|object| object.creature().is_some());
            let mut goal = target.map(Object::position);
            if !is_last && let Some(place) = follow::goal_of_return(world, content, terrain, &walker) {
                route.bend(place, to, terrain, &walker);
                goal = Some(place);
            }
            route.is_old |= goal.is_some_and(|goal| goal.distance_squared(route.looked_at) >= 4.0);
            (!is_last || route.is_old).then_some(route)
        }
        Err(obstacle) => bump(ctx, terrain, &walker, facing, route, obstacle),
    }
}

/// Whether a creature has come near enough to the object of its walk (K1 0x00516630).
fn has_arrived(
    world: &World,
    content: &Content,
    terrain: &Terrain<'_>,
    walker: &Walker,
    route: &Route,
    from: Vec3,
) -> bool {
    let object = world.objects.get(route.walk.object);
    let near = match object.map(Object::object_type) {
        Some(ObjectType::Creature) => {
            let other = terrain.neighbour(route.walk.object);
            other.map(|other| {
                // Its weapon decides for an attacker (K1 0x005bbbf0).
                let is_to_attack = route.walk.is_to_attack;
                let near = if is_to_attack { route.walk.range } else { walker.body.space + other.body.space };
                (other.position, near + 0.3)
            })
        }
        // The way can end beside the place from which one uses the thing, but the walk only ends near that place.
        Some(ObjectType::Door | ObjectType::Placeable) => {
            let reach = Reach::of(world, content, walker.id, route.walk.object);
            reach.map(|Reach { place, range }| (place, range))
        }
        _ => None,
    };
    if near.is_some_and(|(place, range)| from.distance(place) <= range) {
        return true;
    }
    if !route.walk.ends_in_sight {
        return false;
    }
    let is_in_sight = |place: Vec3| {
        terrain.sees(from + EYES, place + EYES, [walker.id, route.walk.object])
            && terrain.is_free_at_eye_height(from + EYES, place + EYES, walker.body.radius)
    };
    let is_in_range = near
        .is_some_and(|(place, range)| route.range > range && from.distance(place) <= route.range && is_in_sight(place));
    let end = route.points.last().filter(|_| route.points.len() > 1);
    let is_at_end = |end: &Vec2| from.truncate().distance(*end) <= route.range && is_in_sight(terrain.on_floor(*end));
    is_in_range || end.is_some_and(is_at_end)
}

/// How a creature goes that wants to go like this. Effects can keep it from running.
fn real_gait(object: &Object, wanted: Gait) -> Gait {
    let cannot_run = object.creature().is_some_and(|creature| creature.condition.cannot_run);
    if cannot_run { Gait::Walk } else { wanted }
}

/// How fast a creature goes, in metres per second. One that sneaks never runs, and each kind of body sneaks at a speed of
/// its own (K1 0x004f1b20, 0x004f1be0).
pub(super) fn speed(content: &Content, object: &Object, gait: Gait) -> f32 {
    let Some(creature) = object.creature() else { return 0.0 };
    let speed = content.bodies().speed(creature.movement.speed);
    let factor = creature.condition.speed;
    match real_gait(object, gait) {
        Gait::Run if !creature.manner.sneaks => speed.run(factor),
        _ if speed.walk(factor) == 0.0 => 0.0,
        _ if creature.manner.sneaks => content.bodies().body(creature.appearance).drive.sneaking_speed,
        _ => speed.walk(factor),
    }
}

/// The share of its speed that a creature has after a step: it takes a second to get to full speed, and slows down over the
/// last half second of the way (K1 0x00512f10).
fn pace(before: f32, left: f32, speed: f32) -> f32 {
    let share = left / (speed * 0.5);
    let mut pace = if share > 1.0 { 1.0 } else { (if share < 0.01 { SLOWEST } else { share.sqrt() }) - STEP };
    if before <= 1.0 {
        pace = pace.min(before + STEP);
    }
    pace.max(SLOWEST)
}

/// Goes a length along the way, unless an object is in front, which it gives back then. The walls of rooms aren't looked at:
/// the way was free of them.
fn stride(
    terrain: &Terrain<'_>,
    walker: &Walker,
    route: &Route,
    from: Vec3,
    mut facing: Vec2,
    mut length: f32,
) -> Result<Stride, ObjectId> {
    let mut here = from.truncate();
    let mut next = route.next as usize;
    while let Some(point) = route.points.get(next) {
        let way = *point - here;
        let distance = way.length();
        if distance > 0.0 {
            facing = way / distance;
            let is_short = length <= distance;
            let to = terrain.on_floor(if is_short { here + facing * length } else { *point });
            let obstacle = terrain.obstacle(walker, terrain.on_floor(here), to);
            if let Some(obstacle) = obstacle.filter(|id| !route.passes || terrain.neighbour(*id).is_none()) {
                return Err(obstacle);
            }
            if is_short {
                return Ok(Stride { to, facing, next, is_last: false });
            }
        }
        length -= distance;
        here = *point;
        next += 1;
    }
    Ok(Stride { to: terrain.on_floor(here), facing, next, is_last: true })
}

/// What a creature does when something is in the way: it goes around a creature, and gives up at anything else
/// (K1 0x00516630).
fn bump<'a>(
    ctx: &mut Ctx<'a>,
    terrain: &mut Terrain<'a>,
    walker: &Walker,
    facing: Vec2,
    mut route: Route,
    obstacle: ObjectId,
) -> Option<Route> {
    const MOST_BUMPS: u32 = 5;
    let id = walker.id;
    let Some(blocker) = terrain.neighbour(obstacle).copied() else {
        // It hears of a door that is shut, but not of one that is moving.
        let is_shut = |door: &Door| door.leaf() == Leaf::Closed && door.goal() == Leaf::Closed;
        if ctx.world.objects.get(obstacle).and_then(Object::door).is_some_and(is_shut) {
            ctx.world.events.signal(ctx.world.clock.now(), obstacle, id, Signal::Blocked(obstacle));
        }
        return None;
    };
    route.bumps += 1;
    if route.bumps > MOST_BUMPS || obstacle == route.walk.object {
        return None;
    }
    let movement = &mut ctx.world.objects.get_mut(id)?.creature_mut()?.movement;
    let is_known =
        |(other, place): (ObjectId, Vec3)| other == obstacle && place.distance_squared(blocker.position) <= 0.000_01;
    if movement.bumped.is_some_and(is_known) {
        return None;
    }
    movement.bumped = Some((obstacle, blocker.position));
    let first = movement.turn;

    // What the blocker thinks of the walker decides.
    let is_enemy = |world: &World, other: ObjectId| {
        faction::reputation(&world.objects, &world.party, &world.factions, id, other) <= faction::ENEMY
    };
    if is_enemy(ctx.world, obstacle) {
        route = fail(ctx, terrain, id, route, obstacle)?;
        if ctx.world.objects.get(id)?.commandable {
            return None;
        }
    }
    let way = (route.points.as_slice(), route.next as usize);
    match detour::around(terrain, walker, facing, &blocker, way, first) {
        Detour::Elsewhere => return None,
        Detour::Blocked => {
            fail(ctx, terrain, id, route, ObjectId::INVALID);
            return None;
        }
        Detour::Arrived => {
            choose_sides(ctx.world, id, obstacle, facing);
            return None;
        }
        Detour::Around { points, next, meets } => {
            (route.points, route.next) = (points, next as u32);
            if let Some(enemy) = meets.filter(|other| is_enemy(ctx.world, *other)) {
                route = fail(ctx, terrain, id, route, enemy)?;
            }
            choose_sides(ctx.world, id, obstacle, facing);
        }
    }
    Some(route)
}

/// Lets two creatures that have met turn to different sides the next time: the walker tries the other side then, and the
/// one it met the side on which the two don't meet again.
fn choose_sides(world: &mut World, walker: ObjectId, blocker: ObjectId, facing: Vec2) {
    let movement = |world: &mut World, id: ObjectId, change: &dyn Fn(&mut super::State)| {
        if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
            change(&mut creature.movement);
        }
    };
    let Some(own) = world.objects.get(walker).and_then(Object::creature).map(|creature| creature.movement.turn.other())
    else {
        return;
    };
    let is_same_way = world.objects.get(blocker).is_some_and(|other| other.orientation.truncate().dot(facing) >= 0.0);
    movement(world, walker, &|movement| movement.turn = own);
    movement(world, blocker, &|movement| movement.turn = if is_same_way { own.other() } else { own });
}

/// Tells a creature's scripts that it can't get past an enemy, or not past anybody. They may give it something else to do;
/// then its way is gone.
fn fail<'a>(
    ctx: &mut Ctx<'a>,
    terrain: &mut Terrain<'a>,
    id: ObjectId,
    route: Route,
    enemy: ObjectId,
) -> Option<Route> {
    put_back(ctx.world, id, Some(route));
    ctx.world.objects.get_mut(id)?.creature_mut()?.movement.enemy = enemy;
    if let Some(script) = ResRef::new("k_def_pathfail01") {
        ctx.run(script, id);
    }
    *terrain = Terrain::new(ctx.world, ctx.content);
    take(ctx.world, id)
}
