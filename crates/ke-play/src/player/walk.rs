//! Walking: the player looks for a way and steers the leader along it, step by step, as a person does with the keyboard.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use ke_frame::ObjectId;
use ke_game::combat;
use ke_game::door::Leaf;
use ke_game::movement::{self, Footing, Line, Obstacle};
use ke_game::object::reach::Reach;
use ke_game::object::{Object, ObjectType};
use ke_math::{Vec2, Vec3};

use super::company::Fetching;
use super::eyes;
use super::fight::{Fighting, View};
use super::using::{Using, leads_away};
use super::{Hands, Progress, Sight, Work};
use crate::route::{Place, Style};

/// Steers the leader to a place, and lets it open the doors that are closed on the way.
#[derive(Debug)]
pub(super) struct Walk {
    /// What the leader shall come near to, and where the way there ends. The way to a door ends before it.
    target: Vec3,
    end: Vec3,
    /// How near is near enough, in metres.
    stop: f32,
    /// How far the player pushes the stick: 1 for running.
    push: f32,
    /// The points that lie ahead, the next one first. The last one can lie beside the target when nobody can stand there.
    /// The player has to look for a way first when there is none.
    way: Option<VecDeque<Vec3>>,
    /// How long the way was when the leader last came forward, and for how many steps it hasn't since.
    left: f32,
    idle_steps: u32,
    /// How often the leader didn't get on.
    halts: u32,
    /// Where the player steered last, in radians against the clock from +X.
    heading: f32,
    /// Whether that way ends before something that is in the way of the rest.
    is_partial: bool,
    /// The closed door that the leader opens now.
    door: Option<Using>,
    /// What was in the way last, and how often the leader went up to it.
    met: (ObjectId, u32),
    /// The doors that the leader opened because there was no way at all.
    tried: Vec<ObjectId>,
}

/// How far a walk got.
#[derive(Debug, PartialEq)]
pub(super) enum Stride {
    Going,
    Arrived,
    /// The leader doesn't get on, whatever the player tries. Here is why.
    Stuck(String),
}

impl Walk {
    pub(super) fn to(target: Vec3, stop: f32) -> Self {
        Self {
            target,
            end: target,
            stop,
            push: 1.0,
            way: None,
            left: f32::INFINITY,
            idle_steps: 0,
            halts: 0,
            heading: 0.0,
            is_partial: false,
            door: None,
            met: (ObjectId::INVALID, 0),
            tried: Vec::new(),
        }
    }

    /// The same walk along a way to another place.
    fn by(mut self, end: Vec3) -> Self {
        self.end = end;
        self
    }

    /// The same walk without running.
    fn slowly(mut self) -> Self {
        self.push = 0.5;
        self
    }

    /// Something else held the player up, and the leader may stand somewhere else now.
    pub(super) fn halt(&mut self) {
        (self.way, self.door) = (None, None);
        (self.left, self.idle_steps) = (f32::INFINITY, 0);
    }

    /// Steers for one step, `elapsed` seconds after the line began.
    pub(super) fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Stride {
        /// How near the leader has to come to a point before it turns to the next one.
        const NEAR: f32 = 0.3;
        /// How many steps without any progress make the player try something else, and how often.
        const PATIENCE: u32 = 60;
        const TRIES: u32 = 8;
        if let Some(door) = &mut self.door {
            match door.go_on(sight, hands, elapsed) {
                Progress::Going => return Stride::Going,
                // When it stays shut, the leader meets it again.
                Progress::Done(_) | Progress::Failed(_) => self.halt(),
            }
        }
        let place = sight.place();
        if flat(self.target, place).length() <= self.stop {
            return Stride::Arrived;
        }
        let way = match &mut self.way {
            Some(way) => way,
            None => {
                // The game's way can lead right through companions who stand in a corridor.
                let around = (self.halts > 1).then(|| look_around(self.end, self.stop, sight)).flatten();
                match around.map_or_else(|| look_for_way(self.end, self.stop, sight), Ok) {
                    Ok(way) => {
                        self.is_partial = false;
                        self.way.insert(way.into())
                    }
                    Err(obstacle) => return self.meet(obstacle, sight),
                }
            }
        };
        while way.front().is_some_and(|point| flat(*point, place).length() < NEAR) {
            way.pop_front();
        }
        let Some(next) = way.front() else {
            if self.is_partial {
                self.halt();
                return Stride::Going;
            }
            return Stride::Arrived;
        };
        let mut wanted = flat(*next, place);
        let left = wanted.length() + length(way);
        if left < self.left - 0.1 {
            (self.left, self.idle_steps) = (left, 0);
        } else {
            self.idle_steps += 1;
        }
        if self.idle_steps > PATIENCE {
            if self.halts == TRIES {
                return Stride::Stuck("the leader doesn't get on".to_owned());
            }
            // Somebody or something is in the way. A few steps to the side, then anew from there.
            if self.idle_steps == PATIENCE + 25 {
                self.halts += 1;
                self.halt();
                return Stride::Going;
            }
            let side = if self.halts.is_multiple_of(2) { wanted.perp() } else { -wanted.perp() };
            wanted = side + wanted * 0.3;
        }
        self.steer(wanted, sight, hands);
        Stride::Going
    }

    /// Goes up to what is in the way, as a person does who wants to get on. A door is opened, somebody may go away, and
    /// often something happens on the way there.
    fn meet(&mut self, obstacle: Obstacle, sight: Sight<'_>) -> Stride {
        const TRIES: u32 = 4;
        let object = match obstacle {
            Obstacle::Object(id) => sight.world.objects.get(id),
            Obstacle::NoWay => {
                let door = self.door_to_try(sight);
                self.tried.extend(door.map(Object::id));
                door
            }
        };
        let Some(object) = object else { return Stride::Stuck(describe(obstacle, sight)) };
        self.met = if self.met.0 == object.id() { (object.id(), self.met.1 + 1) } else { (object.id(), 1) };
        if self.met.1 > TRIES {
            return Stride::Stuck(describe(obstacle, sight));
        }
        if object.door().is_some() {
            self.door = Some(Using::door(object, sight));
        } else {
            match look_for_way(object.position(), 3.0, sight) {
                Ok(way) => (self.way, self.is_partial) = (Some(way.into()), true),
                Err(_) => return Stride::Stuck(describe(obstacle, sight)),
            }
        }
        Stride::Going
    }

    /// The nearest shut door that isn't locked and that the leader hasn't opened yet. Somebody who sees no way looks behind
    /// it.
    fn door_to_try<'a>(&self, sight: Sight<'a>) -> Option<&'a Object> {
        /// How far away the player looks for one, in metres.
        const SIGHT: f32 = 25.0;
        let Sight { world, content, .. } = sight;
        let distance = |object: &Object| flat(object.position(), sight.place()).length();
        let is_shut = |object: &&Object| {
            let is_locked = object.lock().is_some_and(|lock| lock.locked);
            !is_locked
                && !leads_away(object)
                && object.door().is_some_and(|door| !door.fixed && door.goal() == Leaf::Closed)
        };
        let doors = world.objects.of_type(ObjectType::Door).filter(is_shut);
        let doors = doors.filter(|door| !self.tried.contains(&door.id()) && distance(door) <= SIGHT);
        let leads_there = |door: &&Object| {
            let place = Reach::of(world, content, sight.leader(), door.id()).map(|reach| reach.place);
            let way = place.map(|place| movement::way(world, content, sight.leader(), sight.place(), place));
            matches!(way, Some(Ok(_))) || matches!(way, Some(Err(Obstacle::Object(id))) if id == door.id())
        };
        doors.filter(leads_there).min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    /// Goes straight to the target, and on behind it, whatever is there.
    fn push_on(&mut self, sight: Sight<'_>, hands: &mut Hands) {
        let ahead = flat(self.target, sight.place());
        if ahead.length() > self.stop.max(0.2) {
            self.steer(ahead, sight, hands);
        } else {
            (hands.input.heading, hands.input.movement) = (self.heading, Vec2::Y * self.push);
        }
    }

    /// The faster the leader goes, the wider its turns are, and it only turns while it goes. So the player holds back before
    /// a sharp turn, and pushes harder when the leader is one of those who don't move then.
    fn steer(&mut self, wanted: Vec2, sight: Sight<'_>, hands: &mut Hands) {
        /// About how far a point beside the leader has to be to be reached at full speed, in metres.
        const TURNING_CIRCLE: f32 = 4.5;
        let turning = (0.3 + self.idle_steps as f32 * 0.01).min(self.push);
        let facing = sight.world.objects.get(sight.leader()).map_or(Vec2::X, |leader| leader.orientation.truncate());
        let direction = wanted.normalize_or_zero();
        let is_sharp =
            direction.dot(facing) < 0.7 || facing.perp_dot(direction).abs() * TURNING_CIRCLE > wanted.length();
        self.heading = direction.to_angle();
        hands.input.heading = self.heading;
        hands.input.movement = Vec2::Y * if is_sharp { turning } else { self.push };
    }
}

/// Helps the leader to something that he was told to use and doesn't get to by himself: the player takes the controls and
/// walks him there.
#[derive(Debug)]
pub(super) struct Approach {
    /// How many metres farther away than others the leader may stand to do it.
    slack: f32,
    /// Where the leader stays, and since when, in seconds.
    rests: Option<(Vec3, f32)>,
    walk: Option<Box<Walk>>,
    tries: u32,
}

/// What the player does for the leader.
#[derive(Debug, PartialEq)]
pub(super) enum Help {
    /// Nothing: he is there, or on his way.
    Nothing,
    Steers,
    /// The leader is as near as the player could get him. He has to be told again what to do.
    Done,
}

impl Approach {
    pub(super) fn new(slack: f32) -> Self {
        Self { slack, rests: None, walk: None, tries: 0 }
    }

    pub(super) fn go_on(&mut self, thing: ObjectId, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Help {
        /// How long the leader may stay at one spot, in seconds, and how often the player helps.
        const PATIENCE: f32 = 1.5;
        const TRIES: u32 = 3;
        /// How far the leader may go to and fro between his companions without getting on, in metres.
        const SPOT: f32 = 1.0;
        if let Some(walk) = &mut self.walk {
            if sight.world.dialogue.is_active() {
                // The leader still wants to talk. Whoever steers him for a moment makes him give that up.
                let facing = sight.world.objects.get(sight.leader()).map_or(Vec3::X, |leader| leader.orientation);
                (hands.input.heading, hands.input.movement) = (facing.truncate().to_angle(), Vec2::Y);
                return Help::Steers;
            }
            if walk.go_on(sight, hands, elapsed) == Stride::Going {
                return Help::Steers;
            }
            (self.walk, self.rests) = (None, None);
            return Help::Done;
        }
        let place = sight.place();
        let since = match self.rests {
            Some((at, since)) if flat(at, place).length() < SPOT => since,
            _ => self.rests.insert((place, elapsed)).1,
        };
        let Some(Reach { place: goal, range }) = Reach::of(sight.world, sight.content, sight.leader(), thing) else {
            return Help::Nothing;
        };
        if elapsed - since < PATIENCE || flat(goal, place).length() <= range + self.slack || self.tries == TRIES {
            return Help::Nothing;
        }
        self.tries += 1;
        self.walk = Some(Box::new(Walk::to(goal, range * 0.9)));
        Help::Steers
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
    let Err(obstacle) = direct else { return direct };
    // Nobody can stand inside of a thing or of somebody else, so whoever wants to go there stops beside it. A door is opened.
    let is_door = |id| world.objects.get(id).is_some_and(|object| object.door().is_some());
    let reach = if matches!(obstacle, Obstacle::Object(id) if is_door(id)) { stop } else { stop.max(2.3) };
    const DIRECTIONS: u8 = 12;
    for distance in [0.8, 1.2, 1.7, 2.3, 3.0, 4.0].into_iter().take_while(|distance| *distance <= reach) {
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
    if matches!(obstacle, Obstacle::Object(id) if is_door(id)) {
        return direct;
    }
    look_around(target, stop, sight).ok_or(obstacle)
}

/// The way to a target around everything, as the player sees it.
fn look_around(target: Vec3, stop: f32, sight: Sight<'_>) -> Option<Vec<Vec3>> {
    let Sight { world, content, .. } = sight;
    let (leader, from) = (sight.leader(), sight.place());
    let can_stand = |place| movement::can_stand(world, content, leader, place);
    let stop = if can_stand(target) { stop } else { stop.max(2.3) };
    // When somebody stands too near, the leader steps aside first.
    let aside =
        if can_stand(from) { None } else { movement::safe_place(world, content, leader, from, 1.0, Line::Free) };
    let way = eyes::look_around(aside.unwrap_or(from), target, stop, &Footing::of(world, content, leader)?)?;
    Some(aside.into_iter().chain(way).collect())
}

/// Why the player can't do anything now.
pub(super) fn hindrance(sight: Sight<'_>) -> Option<String> {
    let world = sight.world;
    if let Some(talk) = world.dialogue.talk() {
        Some(format!("the conversation {} goes on, entry {}", talk.file(), talk.entry()))
    } else if world.dialogue.is_active() {
        Some("somebody is about to talk".to_owned())
    } else if world.supplies.screen.is_some() {
        Some("a container or a shop is open".to_owned())
    } else if world.clock.is_paused() {
        Some("the game is paused".to_owned())
    } else if combat::is_out(world, sight.leader()) {
        Some("the leader is down".to_owned())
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
    /// Which enemies the leader can get at.
    view: View,
    style: Style,
    /// A fight that came in between, when it began, and how long all of them took, in seconds.
    fight: Option<Fighting>,
    turned: f32,
    fought: f32,
    /// Until when the leader doesn't look back.
    peace_until: f32,
    fetching: Fetching,
    /// Where the leader was when something else held the player up.
    held: Option<Vec3>,
    /// Since when nothing holds the player up any more, in seconds.
    free: Option<f32>,
    /// Where the goal was at the beginning. Somebody who falls on the way soon vanishes.
    known: Option<Vec3>,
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
        let module = sight.world.module.object;
        let known = match &place {
            Place::Tag(tag) => find(sight, tag).map(Object::position),
            Place::Point(_) => None,
        };
        Self {
            place,
            stop,
            slowly,
            through,
            timeout,
            walk: None,
            view: View::default(),
            style: Style::default(),
            fight: None,
            turned: 0.0,
            fought: 0.0,
            peace_until: 0.0,
            fetching: Fetching::default(),
            held: None,
            free: Some(0.0),
            known,
            module,
        }
    }

    /// With fights on the way in this style.
    pub(super) fn fighting(self, style: Style) -> Self {
        Self { style, ..self }
    }

    /// Lets the leader fight when somebody attacks the party. A person doesn't leave the others behind either.
    fn turns_back(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> bool {
        /// How long the leader goes on after a fight that he couldn't win, in seconds.
        const PEACE: f32 = 10.0;
        if self.fight.is_none() && elapsed >= self.peace_until && self.view.is_attacked(sight, elapsed) {
            self.fight = Some(Fighting::on_the_way(&self.style, sight, elapsed));
            self.turned = elapsed;
        }
        let Some(fight) = &mut self.fight else { return false };
        match fight.go_on(sight, hands, elapsed) {
            Progress::Going => return true,
            Progress::Done(_) => {}
            Progress::Failed(_) => self.peace_until = elapsed + PEACE,
        }
        self.fought += elapsed - self.turned;
        (self.fight, self.walk) = (None, None);
        false
    }

    /// Where to go.
    fn plan(&self, sight: Sight<'_>) -> Result<Walk, String> {
        let mut end = None;
        let (place, usual) = match &self.place {
            Place::Point(point) => (point.extend(sight.place().z), 0.5),
            Place::Tag(tag) => {
                let Some(object) = find(sight, tag) else {
                    let known = self.known.ok_or_else(|| format!("nothing here has the tag {tag}"))?;
                    return Ok(Walk::to(known, self.stop.unwrap_or(1.5)));
                };
                let usual = match object.object_type() {
                    ObjectType::Waypoint => 0.4,
                    ObjectType::Trigger => 0.3,
                    ObjectType::Door if self.through => 0.2,
                    ObjectType::Door => 1.8,
                    _ => 1.5,
                };
                if object.door().is_some() && !self.through {
                    let reach = Reach::of(sight.world, sight.content, sight.leader(), object.id());
                    end = reach.map(|reach| reach.place);
                }
                (inside(object, sight), usual)
            }
        };
        let walk = Walk::to(place, self.stop.unwrap_or(usual)).by(end.unwrap_or(place));
        Ok(if self.slowly { walk.slowly() } else { walk })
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
        /// How long a person takes to go on after a conversation, in seconds.
        const REACTION: f32 = 0.3;
        if sight.world.module.object != self.module && self.walk.is_none() {
            // The leader hasn't gone a step: a scene that was still running has brought him here.
            self.module = sight.world.module.object;
        }
        if sight.world.module.object != self.module {
            let into = sight.world.module.name;
            return if self.through {
                Progress::Done(format!("into {into}"))
            } else {
                Progress::Failed(format!("the way led into {into}"))
            };
        }
        if self.turns_back(sight, hands, elapsed) {
            return Progress::Going;
        }
        let hindrance = hindrance(sight);
        if elapsed >= self.timeout + self.fought {
            return Progress::Failed(hindrance.unwrap_or_else(|| "it takes too long".to_owned()));
        }
        if hindrance.is_some() {
            if let Some(walk) = &mut self.walk {
                walk.halt();
            }
            self.held.get_or_insert(sight.place());
            self.free = None;
            return Progress::Going;
        }
        if self.fetching.go_on(sight, hands, elapsed) {
            self.walk = None;
            return Progress::Going;
        }
        // The last script of a conversation often moves the leader. A person isn't quick enough to steer him before that.
        if elapsed - *self.free.get_or_insert(elapsed) < REACTION && self.held.is_some() {
            return Progress::Going;
        }
        if let Some((from, walk)) = self.held.take().zip(self.walk.as_ref())
            && flat(from, sight.place()).length() > 5.0
            && flat(from, walk.target).length() < 3.0
        {
            return Progress::Done("a scene took him away from there".to_owned());
        }
        let walk = match &mut self.walk {
            Some(walk) => walk,
            None => match self.plan(sight) {
                Ok(walk) => self.walk.insert(walk),
                Err(problem) => return Progress::Failed(problem),
            },
        };
        match walk.go_on(sight, hands, elapsed) {
            Stride::Going => Progress::Going,
            // Whoever wants to go through goes on until the module changes.
            Stride::Arrived if self.through => {
                walk.push_on(sight, hands);
                Progress::Going
            }
            Stride::Arrived => Progress::Done(self.fetching.report(sight)),
            Stride::Stuck(problem) => Progress::Failed(problem),
        }
    }
}

/// What stands in the way, for the report.
fn describe(obstacle: Obstacle, sight: Sight<'_>) -> String {
    let Obstacle::Object(id) = obstacle else { return "no way leads there".to_owned() };
    let Some(object) = sight.world.objects.get(id) else { return "something is in the way".to_owned() };
    let lock =
        object.lock().filter(|lock| lock.locked).map_or(String::new(), |lock| format!(", locked, key {}", lock.key));
    format!("{} is in the way{lock}", object.tag())
}
