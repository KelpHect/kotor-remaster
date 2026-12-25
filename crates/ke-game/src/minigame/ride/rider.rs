use std::collections::BTreeMap;

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use super::body::Body;
use super::clips::{Cue, How};
use super::course::Course;
use super::gun::{Bank, Gun};
use crate::object::Objects;

/// Somebody who goes along a track: the player or an enemy.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameRider")]
pub struct Rider {
    /// The number that scripts know it by. Its first model has the same one.
    pub id: ObjectId,
    /// The track. A clip moves the hook in it that the rider hangs on.
    pub track: Body,
    /// What is seen of it. Without any it is gone.
    pub bodies: Vec<Body>,
    /// Its guns that are alike, by the number that the file gives them.
    pub banks: BTreeMap<u32, Bank>,
    /// Its guns.
    pub guns: Vec<Gun>,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is whole.
    pub max_hit_points: i32,
    /// The size of the ball that others run into.
    pub radius: f32,
    /// How many rounds it still goes. Below 0 it never ends.
    pub loops: i32,
    /// How fast it goes, in hundredths of the speed at which the track was made.
    pub speed: f32,
    /// Whether it is on its way.
    pub has_started: bool,
    /// Whether it has lost all its hit points or has run into an obstacle.
    pub is_dead: bool,
    /// What it takes from those that it bumps into.
    pub bump_damage: i32,
    /// For so many seconds bumps don't hurt it.
    pub invulnerable: f32,
    /// How long that lasts after a bump.
    pub invulnerability: f32,
    /// What happened to it.
    pub last: Last,
    /// What scripts have said about its sounds: that of its engine and that of its death.
    pub sounds: [Tone; 2],
}

/// What last happened to somebody or something in a race or at a turret. Scripts ask for it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameLast")]
pub struct Last {
    /// The bullet that hit it.
    pub shot: Shot,
    /// Who shot that.
    pub shooter: ObjectId,
    /// The part of the model that was hit.
    pub part: Box<str>,
    /// Where that was.
    pub point: Vec3,
    /// The bullet that it shot.
    pub fired: Shot,
    /// Whom it bumped into.
    pub follower: ObjectId,
    /// What it ran into.
    pub obstacle: ObjectId,
    /// The change of its hit points.
    pub change: i32,
    /// The mark in a clip that its script heard of, and the model that played the clip.
    pub event: Box<str>,
    pub event_model: ResRef,
}

/// What scripts can know about a bullet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameShot")]
pub struct Shot {
    /// The hit points that it takes.
    pub damage: i32,
    /// Whom it hurts.
    pub target: i32,
    /// The sound of its hit.
    pub sound: ResRef,
}

/// What scripts say about a sound. Only the volume of the engine does anything, and it is 0 until a script changes it, so
/// the engines of both games are silent (K1 0x0066dee0, K2 0x00833ba0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "MinigameTone")]
pub struct Tone {
    /// From 0 to 127.
    pub volume: i32,
    /// How high it is.
    pub frequency: i32,
    /// By how much that may differ.
    pub randomness: i32,
}

/// The node of a track that riders hang on, and the clip that moves it.
const HOOK: &str = "modelhook";
const TRACK: &str = "track";
/// The clip of somebody to whom nothing happens.
pub(super) const READY: &str = "Ready_01";

impl Rider {
    /// Puts together what the files say about the player or an enemy. Its scripts haven't run yet, and it has no guns
    /// (K1 0x0066dee0, 0x0066fff0).
    pub(super) fn new(course: &Course, place: usize, id: ObjectId, objects: &mut Objects, step: u64) -> Option<Self> {
        let from = course.rider(place).filter(|rider| course.can_ride(rider))?;
        let track = Body::new(course, objects.reserve(1), from.track, step, (course.track(from.track), Quat::IDENTITY));
        let start = track.hook(course, HOOK).unwrap_or((track.position, track.turn));
        let mut bodies = Vec::new();
        for model in from.models.iter().filter(|body| course.rig(body.model).is_some()) {
            let id = if bodies.is_empty() { id } else { objects.reserve(1) };
            bodies.push(Body::new(course, id, model.model, step, start).steered(place == 0 && model.rotates));
        }
        let given = |value: u32| i32::try_from(value).ok().filter(|value| *value > 0).unwrap_or(100);
        Some(Self {
            id,
            track,
            bodies,
            banks: BTreeMap::new(),
            guns: Vec::new(),
            hit_points: given(from.hit_points),
            max_hit_points: given(from.max_hit_points),
            radius: from.radius.max(0.0),
            loops: 1,
            speed: 100.0,
            has_started: false,
            is_dead: false,
            bump_damage: from.bump_damage,
            invulnerable: 0.0,
            invulnerability: from.invincibility.max(0.0),
            last: Last::default(),
            sounds: [Tone::default(); 2],
        })
    }

    /// Gives it its guns: one at every node `gunbank` with a number that the file knows (K1 0x0066f440, 0x0066e490).
    pub(super) fn arm(&mut self, course: &Course, place: usize, objects: &mut Objects, step: u64) {
        for from in course.rider(place).map(|rider| rider.guns.as_slice()).unwrap_or_default() {
            if let Some(bank) = Bank::new(from) {
                self.banks.entry(from.id).or_insert(bank);
            }
        }
        for body in &self.bodies {
            let Some(rig) = course.rig(body.model) else { continue };
            for (node, name) in rig.model().nodes.iter().map(|node| &node.name).enumerate() {
                let Some(number) = bank_number(name) else { continue };
                let Some(bank) = self.banks.get(&number) else { continue };
                let place = body.hook_at(node).unwrap_or((body.position, body.turn));
                let mut gun = Body::new(course, objects.reserve(1), bank.gun_model, step, place);
                gun.play(course, "ready", How::default());
                self.guns.push(Gun::new(number, gun, body.id, node));
            }
        }
    }

    /// Where its first model is, which is its place for scripts (K1 0x0066d5d0).
    pub fn position(&self) -> Vec3 {
        self.bodies.first().map_or(Vec3::ZERO, |body| body.position)
    }

    /// Where the hook of its track is.
    pub(super) fn hook(&self, course: &Course) -> (Vec3, Quat) {
        self.track.hook(course, HOOK).unwrap_or((self.track.position, self.track.turn))
    }

    /// Goes at another speed (K1 0x0066c870).
    pub(super) fn set_speed(&mut self, course: &Course, speed: f32) {
        self.speed = speed;
        if self.has_started {
            self.run_track(course, speed);
        }
    }

    fn run_track(&mut self, course: &Course, speed: f32) {
        let once = self.loops == 1;
        let how = How { once, tells_rounds: !once, in_step: true, ..How::default() };
        self.track.play_at(course, TRACK, speed * 0.01, how);
    }

    /// Starts (K1 0x006701c0, K2 0x00834aa0).
    pub(super) fn go(&mut self, course: &Course, game: Game) {
        if self.has_started {
            return;
        }
        self.play(course, READY, How::default());
        // In K1 it goes round and round at first, and nobody hears of that before its speed changes.
        let how = match game {
            Game::K1 => How::default(),
            Game::K2 => How { once: self.loops == 1, tells_rounds: true, ..How::default() },
        };
        self.track.play_at(course, TRACK, self.speed * 0.01, how);
        self.has_started = true;
    }

    /// Stops where it is (K1 0x0066d440).
    pub(super) fn stop(&mut self, course: &Course) {
        if self.has_started {
            self.run_track(course, 0.0);
            self.has_started = false;
        }
    }

    /// K2: goes back to the start of its track and stands still there until its speed changes (K2 0x0083e820).
    pub(super) fn rewind(&mut self, course: &Course) {
        if let Some(rig) = course.rig(self.track.model) {
            self.track.clips.stop(rig, TRACK);
            self.track.clips.start(rig, TRACK, 0.0, How { at_once: true, ..How::default() });
        }
    }

    /// Gives the guns of a bank another model (K1 0x006740d0).
    pub(super) fn change_guns(&mut self, course: &Course, number: u32, model: ResRef, step: u64) {
        let Some(bank) = self.banks.get_mut(&number).filter(|_| course.rig(model).is_some()) else { return };
        bank.gun_model = model;
        for gun in self.guns.iter_mut().filter(|gun| gun.bank == number) {
            gun.body = Body::new(course, gun.body.id, model, step, (gun.body.position, gun.body.turn));
            gun.body.play(course, "ready", How::default());
        }
    }

    /// Plays a clip on everything that is seen of it.
    pub(super) fn play(&mut self, course: &Course, clip: &str, how: How) {
        for body in &mut self.bodies {
            body.play(course, clip, how);
        }
    }

    /// Lets its guns shake after a bump (K1 0x00673fd0).
    pub(super) fn shake_guns(&mut self, course: &Course) {
        for gun in &mut self.guns {
            gun.body.play(course, "damage", How { once: true, ..How::default() });
            gun.body.play(course, "ready", How { queued: true, ..How::default() });
        }
    }

    /// Lets its clips go on for a step, and brings its models to where the hook is afterwards. `seat` says where what is
    /// steered is then. What happened in the clips is told with the model that they belong to.
    pub(super) fn advance(
        &mut self,
        course: &Course,
        now: u64,
        seat: impl Fn((Vec3, Quat)) -> (Vec3, Quat),
        cues: &mut Vec<(ResRef, Cue)>,
    ) {
        let mut heard = Vec::new();
        self.track.advance(course, now, &mut heard);
        cues.extend(heard.drain(..).map(|cue| (self.track.model, cue)));
        let hook = self.hook(course);
        for body in &mut self.bodies {
            body.advance(course, now, &mut heard);
            cues.extend(heard.drain(..).map(|cue| (body.model, cue)));
            body.go(if body.is_steered { seat(hook) } else { hook });
        }
        if self.is_dead {
            self.bodies.retain(|body| !body.is_gone());
        }
    }
}

/// The number of a bank that a node belongs to, such as 1 for `gunbank1`.
fn bank_number(node: &str) -> Option<u32> {
    let start = node.get(..7).filter(|start| start.eq_ignore_ascii_case("gunbank"))?;
    let rest = &node[start.len()..];
    let end = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_says_which_bank_its_gun_belongs_to() {
        let numbers = ["gunbank0", "GunBank12-left", "gunbank", "gunhook1", "gun"].map(bank_number);
        assert_eq!(numbers, [Some(0), Some(12), None, None, None]);
    }
}
