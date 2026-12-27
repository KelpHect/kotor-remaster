//! Doors, boxes and other things: the player points at one, and the leader walks up to it and does what is usual with it.

use ke_frame::{Command, ObjectId, PlayerAction};
use ke_game::door::Leaf;
use ke_game::item::Screen;
use ke_game::object::Object;
use ke_game::object::reach::Reach;

use super::things::find;
use super::walk::{Approach, Goto, Help, hindrance};
use super::{Hands, Progress, Sight, Work};
use crate::route::{DoorResult, Place};

/// What has to come of it.
#[derive(Clone, Debug)]
enum Goal {
    /// Anything that shows that the thing was used: a door moves, a box opens, a script runs.
    Use,
    /// The door opens, or it is locked and its script for that runs.
    Open(DoorResult),
    /// The door stands open, so that somebody can walk through.
    Way,
    /// The lock opens.
    Unlock,
    /// It breaks.
    Bash,
}

/// A line that lets the leader use something.
#[derive(Debug)]
pub(super) struct Using {
    thing: ObjectId,
    goal: Goal,
    timeout: f32,
    /// The module object at the beginning. Another one means that the leader went through a door.
    module: ObjectId,
    was_open: bool,
    /// When the player last pointed at the thing, in seconds since the line began, and how often he did.
    asked: Option<f32>,
    asks: u32,
    /// Since when the leader has been done without anything to show for it.
    done: Option<f32>,
    approach: Approach,
    /// The walk through a door that leads to another module. Whoever uses one wants to get there.
    leaving: Option<Box<Goto>>,
}

/// How far the leader may be from something to open it without walking there, in metres.
const REACH: f32 = 3.0;

impl Using {
    /// Uses the nearest thing with a tag, or the one that holds an item.
    pub(super) fn new(
        tag: &str,
        holding: Option<&str>,
        nth: usize,
        timeout: f32,
        sight: Sight<'_>,
    ) -> Result<Self, String> {
        let holds = |object: &Object| holding.is_none_or(|item| find(sight, object.id(), item).is_some());
        let mut things: Vec<&Object> = things(sight, tag).filter(|object| holds(object)).collect();
        let order = |object: &Object| {
            let is_scenery = object.placeable().is_some_and(|placeable| !placeable.usable);
            (is_scenery, (object.position() - sight.place()).truncate().length())
        };
        things.sort_by(|a, b| {
            let (a, b) = (order(a), order(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        let thing = things.get(nth.min(things.len().saturating_sub(1)));
        let thing = thing.ok_or_else(|| match holding {
            Some(item) => format!("no {tag} holds {item}"),
            None => format!("no door or thing has the tag {tag}"),
        })?;
        Ok(Self::on(thing, Goal::Use, timeout, sight))
    }

    /// Opens a door that is within reach.
    pub(super) fn open(tag: &str, result: DoorResult, sight: Sight<'_>) -> Result<Self, String> {
        let door = near(sight, tag)?;
        Ok(Self::on(door, Goal::Open(result), 12.0, sight))
    }

    /// Opens a door on the way to somewhere else.
    pub(super) fn door(door: &Object, sight: Sight<'_>) -> Self {
        Self::on(door, Goal::Way, f32::INFINITY, sight)
    }

    /// Picks a lock that is within reach.
    pub(super) fn unlock(tag: &str, sight: Sight<'_>) -> Result<Self, String> {
        let thing = near(sight, tag)?;
        Ok(Self::on(thing, Goal::Unlock, 60.0, sight))
    }

    /// Breaks the nearest door or box with a tag open.
    pub(super) fn bash(tag: &str, timeout: f32, sight: Sight<'_>) -> Result<Self, String> {
        Ok(Self::on(nearest(sight, tag)?, Goal::Bash, timeout, sight))
    }

    fn on(thing: &Object, goal: Goal, timeout: f32, sight: Sight<'_>) -> Self {
        Self {
            thing: thing.id(),
            goal,
            timeout,
            module: sight.world.module.object,
            was_open: is_open(thing),
            asked: None,
            asks: 0,
            done: None,
            approach: Approach::new(0.3),
            leaving: None,
        }
    }

    fn action(&self, thing: &Object) -> PlayerAction {
        match self.goal {
            Goal::Unlock => PlayerAction::Unlock,
            Goal::Bash => PlayerAction::Bash,
            _ if thing.door().is_some() => PlayerAction::Open,
            _ if thing.trigger().is_some() => PlayerAction::DisableMine,
            _ => PlayerAction::Use,
        }
    }

    /// Whether the thing shows that the leader has reached the goal.
    fn success(&self, thing: &Object, sight: Sight<'_>) -> Option<String> {
        let is_locked = thing.lock().is_some_and(|lock| lock.locked);
        match &self.goal {
            // The map of the galaxy or something else that the player has to answer.
            Goal::Use if self.asked.is_some() && sight.world.clock.is_paused() => Some("a screen is open".to_owned()),
            // What a computer or a door has to say comes before anything else that it does. The script of a star map lets
            // somebody else talk.
            Goal::Use
                if sight
                    .world
                    .dialogue
                    .talk()
                    .is_some_and(|talk| talk.owner() == self.thing || self.asks > 0 && was_used(thing, sight)) =>
            {
                Some("it talks".to_owned())
            }
            Goal::Unlock => (!is_locked).then(String::new),
            Goal::Bash => (!is_locked || thing.hit_points <= 0).then(String::new),
            Goal::Way => stands_open(thing).then(String::new),
            // A script often lets somebody say something about a door that doesn't open.
            Goal::Open(DoorResult::Any) if self.asked.is_some() && sight.world.dialogue.is_active() => {
                Some("somebody talks about it".to_owned())
            }
            Goal::Use if self.asked.is_some() && is_locked && is_near(thing, sight) && has_talk(sight) => {
                Some("somebody talks about it".to_owned())
            }
            Goal::Open(DoorResult::NeedsKey(_)) => None,
            Goal::Use | Goal::Open(_) if sight.world.supplies.screen == Some(Screen::Container(self.thing)) => {
                Some("it is open".to_owned())
            }
            Goal::Use | Goal::Open(_) => (thing.door().is_some() && is_open(thing) != self.was_open)
                .then(|| if self.was_open { "closed" } else { "opened" }.to_owned()),
        }
    }

    /// What to say when the leader has done what he could and nothing shows for it.
    fn verdict(&self, thing: &Object, sight: Sight<'_>) -> Result<String, String> {
        let locked = thing.lock().filter(|lock| lock.locked).map(|lock| lock.key.to_string());
        let distance = (thing.position() - sight.place()).truncate().length();
        match (&self.goal, locked) {
            (Goal::Open(DoorResult::NeedsKey(key)), Some(is)) if is.eq_ignore_ascii_case(key) => {
                Ok("it needs its key".to_owned())
            }
            (Goal::Open(DoorResult::Any), Some(_)) => Ok("it is locked".to_owned()),
            (_, Some(key)) => Err(format!("it is locked, key {key}")),
            (Goal::Use, None) if thing.door().is_none() && distance <= REACH => Ok("used".to_owned()),
            _ => Err(format!("nothing came of it, {distance:.1} m away")),
        }
    }
}

/// The doors and placeables with a tag that are in the area, and the mines that somebody has noticed.
fn things<'a>(sight: Sight<'a>, tag: &str) -> impl Iterator<Item = &'a Object> {
    let world = sight.world;
    // Routes write the tag of what the dead leave behind as one word.
    let tag = if tag.eq_ignore_ascii_case("BodyBag") { "Body Bag" } else { tag };
    let all = world.objects.by_tag(tag.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    let leader = sight.leader();
    all.filter(move |object| match object.trap() {
        Some(mine) => mine.is_noticed_by(leader),
        None => {
            (object.door().is_some() || object.placeable().is_some()) && world.objects.placed().contains(&object.id())
        }
    })
}

/// The nearest thing with a tag.
fn nearest<'a>(sight: Sight<'a>, tag: &str) -> Result<&'a Object, String> {
    let distance = |object: &Object| (object.position() - sight.place()).truncate().length();
    let nearest = things(sight, tag).min_by(|a, b| distance(a).total_cmp(&distance(b)));
    nearest.ok_or_else(|| format!("no door or thing has the tag {tag}"))
}

/// The nearest thing with a tag, when it is within reach.
fn near<'a>(sight: Sight<'a>, tag: &str) -> Result<&'a Object, String> {
    let nearest = nearest(sight, tag)?;
    let distance = (nearest.position() - sight.place()).truncate().length();
    if distance <= REACH { Ok(nearest) } else { Err(format!("it is {distance:.1} m away, out of reach")) }
}

/// Whether a door leads to another module.
pub(super) fn leads_away(thing: &Object) -> bool {
    let passage = thing.door().and_then(|door| door.passage.as_ref());
    passage.is_some_and(|passage| !passage.module.is_empty())
}

/// Whether a member of the party used a thing last and still stands beside it.
fn was_used(thing: &Object, sight: Sight<'_>) -> bool {
    let world = sight.world;
    let user = world.objects.get(thing.last.used_by).filter(|user| world.party.contains(user.id()));
    user.is_some_and(|user| (user.position() - thing.position()).truncate().length() <= REACH)
}

/// Whether the leader stands where a thing is used.
fn is_near(thing: &Object, sight: Sight<'_>) -> bool {
    Reach::of(sight.world, sight.content, sight.leader(), thing.id())
        .is_some_and(|reach| (reach.place - sight.place()).truncate().length() <= reach.range + 0.3)
}

fn has_talk(sight: Sight<'_>) -> bool {
    sight.world.dialogue.talk().is_some()
}

/// Whether a door is open or about to open.
fn is_open(thing: &Object) -> bool {
    thing.door().is_some_and(|door| door.goal() != Leaf::Closed)
}

/// Whether somebody can walk through a door.
fn stands_open(thing: &Object) -> bool {
    thing.door().is_some_and(|door| door.leaf() != Leaf::Closed)
}

impl Work for Using {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        /// How long a script may take to answer, in seconds, and how often the player points at a thing.
        const ANSWER: f32 = 3.0;
        const ASKS: u32 = 25;
        let world = sight.world;
        if world.module.object != self.module {
            return Progress::Done(format!("into {}", world.module.name));
        }
        let Some(thing) = world.objects.get(self.thing) else {
            // Many things are taken away by their own script when somebody has used them.
            let gone = "it is gone".to_owned();
            return if self.asked.is_some() { Progress::Done(gone) } else { Progress::Failed(gone) };
        };
        if self.leaving.is_some() && !is_open(thing) {
            // Some doors shut themselves after a while. The leader opens it once more.
            (self.leaving, self.asked) = (None, None);
        }
        if let Some(leaving) = &mut self.leaving {
            return leaving.go_on(sight, hands, elapsed);
        }
        let is_leaving = matches!(self.goal, Goal::Use) && is_open(thing) && leads_away(thing);
        if is_leaving && stands_open(thing) {
            let place = Place::Point(thing.position().truncate());
            self.leaving = Some(Box::new(Goto::new(place, None, false, true, self.timeout, sight)));
            return Progress::Going;
        }
        if !is_leaving && let Some(detail) = self.success(thing, sight) {
            return Progress::Done(detail);
        }
        let hindrance = hindrance(sight);
        if elapsed >= self.timeout {
            return Progress::Failed(hindrance.unwrap_or_else(|| "it takes too long".to_owned()));
        }
        if hindrance.is_some() {
            // Something took the control away. The player points at the thing again afterwards.
            (self.asked, self.done) = (None, None);
            return Progress::Going;
        }
        if (is_leaving || matches!(self.goal, Goal::Way)) && is_open(thing) {
            // It is on its way. Whoever walks on now runs into the leaf and past the doorway.
            return Progress::Going;
        }
        let is_busy = world.objects.get(sight.leader()).is_some_and(|leader| !leader.tasks.is_empty());
        let Some(asked) = self.asked else {
            self.asks += 1;
            self.asked = Some(elapsed);
            hands.give(Command::Act { action: self.action(thing), target: self.thing });
            return Progress::Going;
        };
        match self.approach.go_on(self.thing, sight, hands, elapsed) {
            Help::Nothing => {}
            Help::Steers => return Progress::Going,
            Help::Done => {
                (self.asked, self.done) = (None, None);
                return Progress::Going;
            }
        }
        if is_busy || elapsed - asked < 0.1 {
            self.done = None;
            return Progress::Going;
        }
        let done = *self.done.get_or_insert(elapsed);
        if matches!(self.goal, Goal::Unlock | Goal::Bash) && self.asks < ASKS {
            // A lock that didn't open is tried again, and so is one that somebody was called away from.
            self.asked = None;
            return Progress::Going;
        }
        if elapsed - done < ANSWER {
            return Progress::Going;
        }
        match self.verdict(thing, sight) {
            Ok(detail) => Progress::Done(detail),
            Err(problem) => Progress::Failed(problem),
        }
    }
}
