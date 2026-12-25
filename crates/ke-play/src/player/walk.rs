//! Walking: the player looks for a way and steers the leader along it, step by step, as a person does with the keyboard.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use ke_frame::ObjectId;
use ke_game::movement::{self, Obstacle};
use ke_game::object::{Object, ObjectType};
use ke_math::{Vec2, Vec3};

use super::{Hands, Progress, Sight, Work};
use crate::route::Place;

/// Steers the leader to a place.
#[derive(Clone, Debug)]
pub(super) struct Walk {
    /// What the leader shall come near to.
    target: Vec3,
    /// How near is near enough, in metres.
    stop: f32,
    /// How far the player pushes the stick: 1 for running.
    push: f32,
    /// The points that lie ahead, the next one first. The last one can lie beside the target when nobody can stand there.
    way: VecDeque<Vec3>,
    /// How long the way was when the leader last came forward, and for how many steps it hasn't since.
    left: f32,
    idle_steps: u32,
    /// How often the leader didn't get on.
    halts: u32,
}

/// How far a walk got.
#[derive(Debug, PartialEq)]
pub(super) enum Stride {
    Going,
    Arrived,
    /// The leader doesn't get on, whatever the player tries.
    Stuck,
}

impl Walk {
    /// How many steps without any progress make the player try something else.
    const PATIENCE: u32 = 60;
    /// How often the player tries something else.
    const TRIES: u32 = 8;

    /// Looks for a way.
    pub(super) fn to(target: Vec3, stop: f32, sight: Sight<'_>) -> Result<Self, Obstacle> {
        let way = look_for_way(target, stop, sight)?;
        Ok(Self { target, stop, push: 1.0, way: way.into(), left: f32::INFINITY, idle_steps: 0, halts: 0 })
    }

    /// The same walk without running.
    pub(super) fn slowly(mut self) -> Self {
        self.push = 0.5;
        self
    }

    /// Steers for one step.
    pub(super) fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands) -> Stride {
        /// How near the leader has to come to a point before it turns to the next one.
        const NEAR: f32 = 0.3;
        let place = sight.place();
        if flat(self.target, place).length() <= self.stop {
            return Stride::Arrived;
        }
        while self.way.front().is_some_and(|point| flat(*point, place).length() < NEAR) {
            self.way.pop_front();
        }
        let Some(next) = self.way.front() else { return Stride::Arrived };
        let left = flat(*next, place).length() + length(&self.way);
        if left < self.left - 0.1 {
            (self.left, self.idle_steps) = (left, 0);
        } else {
            self.idle_steps += 1;
        }
        let mut wanted = flat(*next, place);
        if self.idle_steps > Self::PATIENCE {
            if self.halts == Self::TRIES {
                return Stride::Stuck;
            }
            // Somebody or something is in the way. A few steps to the side, then anew from there.
            if self.idle_steps < Self::PATIENCE + 25 {
                let side = if self.halts.is_multiple_of(2) { wanted.perp() } else { -wanted.perp() };
                wanted = side + wanted * 0.3;
            } else {
                self.halts += 1;
                (self.left, self.idle_steps) = (f32::INFINITY, 0);
                if let Ok(way) = look_for_way(self.target, self.stop, sight) {
                    self.way = way.into();
                }
                return Stride::Going;
            }
        }
        self.steer(wanted, sight, hands);
        Stride::Going
    }

    /// The faster the leader goes, the wider its turns are, and it only turns while it goes. So the player holds back before
    /// a sharp turn, and pushes harder when the leader is one of those who don't move then.
    fn steer(&self, wanted: Vec2, sight: Sight<'_>, hands: &mut Hands) {
        /// About how far a point beside the leader has to be to be reached at full speed, in metres.
        const TURNING_CIRCLE: f32 = 4.5;
        let turning = (0.3 + self.idle_steps as f32 * 0.01).min(self.push);
        let facing = sight.world.objects.get(sight.leader()).map_or(Vec2::X, |leader| leader.orientation.truncate());
        let direction = wanted.normalize_or_zero();
        let is_sharp =
            direction.dot(facing) < 0.7 || facing.perp_dot(direction).abs() * TURNING_CIRCLE > wanted.length();
        hands.input.heading = direction.to_angle();
        hands.input.movement = Vec2::Y * if is_sharp { turning } else { self.push };
    }
}

/// The way on the ground from `b` to `a`.
fn flat(a: Vec3, b: Vec3) -> Vec2 {
    (a - b).truncate()
}

/// How long the way is from the first of some points to the last.
fn length(way: &VecDeque<Vec3>) -> f32 {
    way.iter().zip(way.iter().skip(1)).map(|(a, b)| flat(*a, *b).length()).sum()
}

/// The way to a target, or to a place beside it when it can't be reached itself, such as a box or a closed door.
fn look_for_way(target: Vec3, stop: f32, sight: Sight<'_>) -> Result<Vec<Vec3>, Obstacle> {
    let Sight { world, content, .. } = sight;
    let (leader, from) = (sight.leader(), sight.place());
    let way = |to| movement::way(world, content, leader, from, to);
    let direct = way(target);
    if direct.is_ok() || stop < 0.6 {
        return direct;
    }
    const DIRECTIONS: u8 = 12;
    for distance in [0.8, 1.2, 1.7, 2.3, 3.0, 4.0].into_iter().take_while(|distance| *distance <= stop) {
        let around = (0..DIRECTIONS).map(|number| Vec2::from_angle(f32::from(number) * TAU / f32::from(DIRECTIONS)));
        let places = around.map(|direction| target + (direction * distance).extend(0.0));
        let places = places.filter(|place| movement::can_stand(world, content, leader, *place));
        let ways = places.filter_map(|place| way(place).ok());
        let total = |way: &Vec<Vec3>| {
            let start = way.first().map_or(0.0, |first| flat(*first, from).length());
            start + length(&way.iter().copied().collect())
        };
        if let Some(way) = ways.min_by(|a, b| total(a).total_cmp(&total(b))) {
            return Ok(way);
        }
    }
    direct
}

/// Why the player can't do anything now.
pub(super) fn hindrance(sight: Sight<'_>) -> Option<&'static str> {
    let world = sight.world;
    if world.supplies.screen.is_some() {
        Some("a container or a shop is open")
    } else if world.clock.is_paused() {
        Some("the game is paused")
    } else if world.is_dead(sight.leader()) {
        Some("the leader is down")
    } else {
        None
    }
}

/// The nearest object with a tag. Waypoints come before everything else.
pub(super) fn find<'a>(sight: Sight<'a>, tag: &str) -> Option<&'a Object> {
    let world = sight.world;
    let place = sight.place();
    let all = world.objects.by_tag(tag.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    let placed = all.filter(|object| world.objects.placed().contains(&object.id()));
    placed.min_by(|a, b| {
        let key =
            |object: &Object| (object.object_type() != ObjectType::Waypoint, flat(object.position(), place).length());
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    })
}

/// A line that lets the leader walk somewhere.
#[derive(Debug)]
pub(super) struct Goto {
    place: Place,
    stop: Option<f32>,
    slowly: bool,
    through: bool,
    timeout: f32,
    walk: Option<Walk>,
    /// The module object at the beginning. Another one means that the leader went through a door.
    module: ObjectId,
}

impl Goto {
    pub(super) fn new(
        place: Place,
        stop: Option<f32>,
        slowly: bool,
        through: bool,
        timeout: f32,
        sight: Sight<'_>,
    ) -> Self {
        Self { place, stop, slowly, through, timeout, walk: None, module: sight.world.module.object }
    }

    /// Where to go, and how near is near enough.
    fn target(&self, sight: Sight<'_>) -> Result<(Vec3, f32), String> {
        let (place, usual) = match &self.place {
            Place::Point(point) => (point.extend(sight.place().z), 0.5),
            Place::Tag(tag) => {
                let object = find(sight, tag).ok_or_else(|| format!("nothing here has the tag {tag}"))?;
                let usual = match object.object_type() {
                    ObjectType::Waypoint => 0.4,
                    ObjectType::Trigger => 0.3,
                    ObjectType::Door => 1.8,
                    _ => 1.5,
                };
                (inside(object, sight), usual)
            }
        };
        Ok((place, self.stop.unwrap_or(usual)))
    }
}

/// Where an object is. A trigger can lie beside its own position, so it is a point on its ground.
fn inside(object: &Object, sight: Sight<'_>) -> Vec3 {
    let Some(region) = sight.world.area.region(object.id()).filter(|_| object.trigger().is_some()) else {
        return object.position();
    };
    let middle = |corners: &[Vec3]| corners.iter().copied().fold(Vec3::ZERO, |a, b| a + b) / corners.len() as f32;
    let corners = &region.outline;
    let points = std::iter::once(corners.as_slice()).chain(corners.windows(3)).map(middle);
    points.into_iter().find(|point| region.contains(*point)).unwrap_or_else(|| object.position())
}

impl Work for Goto {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        if sight.world.module.object != self.module {
            let into = sight.world.module.name;
            return if self.through {
                Progress::Done(format!("into {into}"))
            } else {
                Progress::Failed(format!("the way led into {into}"))
            };
        }
        let hindrance = hindrance(sight);
        if elapsed >= self.timeout {
            return Progress::Failed(hindrance.map_or_else(|| "it takes too long".to_owned(), |why| (*why).to_owned()));
        }
        if hindrance.is_some() {
            self.walk = None;
            return Progress::Going;
        }
        let walk = match &mut self.walk {
            Some(walk) => walk,
            None => {
                let (target, stop) = match self.target(sight) {
                    Ok(target) => target,
                    Err(problem) => return Progress::Failed(problem),
                };
                match Walk::to(target, stop, sight) {
                    Ok(walk) => self.walk.insert(if self.slowly { walk.slowly() } else { walk }),
                    Err(obstacle) => return Progress::Failed(describe(obstacle, sight)),
                }
            }
        };
        match walk.go_on(sight, hands) {
            Stride::Going => Progress::Going,
            // Whoever wants to go through goes on until the module changes.
            Stride::Arrived if self.through => Progress::Going,
            Stride::Arrived => Progress::Done(String::new()),
            Stride::Stuck => Progress::Failed("the leader doesn't get on".to_owned()),
        }
    }
}

/// What stands in the way, for the report.
pub(super) fn describe(obstacle: Obstacle, sight: Sight<'_>) -> String {
    let Obstacle::Object(id) = obstacle else { return "no way leads there".to_owned() };
    let Some(object) = sight.world.objects.get(id) else { return "something is in the way".to_owned() };
    let lock =
        object.lock().filter(|lock| lock.locked).map_or(String::new(), |lock| format!(", locked, key {}", lock.key));
    format!("{} is in the way{lock}", object.tag())
}
