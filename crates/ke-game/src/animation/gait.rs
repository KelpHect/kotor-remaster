use std::f32::consts::PI;

use ke_frame::ObjectId;
use ke_math::real::{atan2, cos, sin};
use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use super::body::{Body, Kind};
use super::state::{Moment, State, is_spoken};
use super::{Animation, STEPS_PER_SECOND};

/// Where the picture of a creature is and which way it looks. The creature itself turns at once, its picture follows bit by
/// bit.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Stand {
    /// Where the creature was in the last step.
    place: Vec3,
    /// Which way the picture looks, with length 1. Nothing before the creature was seen for the first time.
    facing: Vec3,
    /// The direction to which the picture has turned.
    turned_to: Vec3,
    /// How far the picture leans with the slope under it.
    tilt: Quat,
    /// Whether it still leans on.
    leans_on: bool,
    /// Whom the head follows, and up to how many metres away.
    pub(super) follows: Option<(ObjectId, f32)>,
    /// Whether its wheels are heard, and if so, whether it rolls fast.
    pub(super) rolls: Option<bool>,
}

impl Stand {
    /// Which way the picture looks, if it was ever there.
    pub(crate) fn facing(&self) -> Option<Vec3> {
        Some(self.facing).filter(|facing| *facing != Vec3::ZERO)
    }

    /// How far the picture leans with the slope under it.
    pub(crate) fn tilt(&self) -> Quat {
        self.tilt
    }

    /// Lets the picture stand at a right angle to this direction. In every step it goes half of the way
    /// (K1 0x0069de90).
    pub(super) fn lean(&mut self, up: Vec3) {
        let goal = Quat::from_rotation_arc(Vec3::Z, up);
        let is_there = self.tilt.dot(goal).abs() > 0.999_999;
        self.tilt = if is_there { goal } else { self.tilt.slerp(goal, 0.5) };
        self.leans_on = !is_there;
    }

    /// Whom the head follows, and up to how many metres away.
    pub(crate) fn follows(&self) -> Option<(ObjectId, f32)> {
        self.follows
    }

    /// Whether the picture isn't yet as the creature is.
    pub(super) fn is_behind(&self, place: Vec3, facing: Vec3) -> bool {
        self.place != place || self.leans_on || self.rolls.is_some() || self.turned_to != facing
    }

    /// How fast the ground went by since the last step, in metres per second. Nothing when it didn't.
    pub(super) fn covered(&mut self, place: Vec3) -> Option<f32> {
        /// Nobody goes that far in a step. That was a jump.
        const JUMP: f32 = 2.0;
        let way = std::mem::replace(&mut self.place, place).distance(place);
        (0.0 < way && way < JUMP).then_some(way * STEPS_PER_SECOND as f32)
    }

    /// Notes that the picture looks where it should.
    pub(super) fn arrive(&mut self, facing: Vec3) {
        self.turned_to = facing;
    }

    /// Lets the picture look where the creature looks.
    pub(super) fn turn_at_once(&mut self, towards: Vec3) {
        self.facing = towards;
    }

    /// Turns the picture towards where the creature looks (K1 0x00611850).
    pub(super) fn turn(&mut self, goal: Vec3, state: &mut State, now: Moment, body: &Body<'_>) {
        /// How far it turns at most in a step, in radians.
        const MOST: f32 = 4.0 / STEPS_PER_SECOND as f32;
        if self.facing == Vec3::ZERO {
            return self.facing = goal;
        }
        let ahead = self.facing.dot(goal);
        let side = if self.facing.cross(goal).z < 0.0 { -1.0 } else { 1.0 };
        // The original counts from north to both sides, and so finds a small turn large that goes through the south.
        let yaw = |direction: Vec3| atan2(direction.x.into(), direction.y.into()) as f32;
        if ahead < 1.0 && (yaw(self.facing) - yaw(goal)).abs() > PI / 12.0 {
            step_around(side, state, now, body);
        }
        let hurry = if state.now() == Animation::RUN { 6.0 } else { 3.0 };
        let angle = f64::from(((1.0 - ahead) * hurry).clamp(0.55, 1.0) * MOST);
        self.facing = if ahead >= cos(angle) as f32 {
            goal
        } else {
            let (sin, cos) = (side * sin(angle) as f32, cos(angle) as f32);
            let Vec3 { x, y, .. } = self.facing;
            Vec3::new(cos * x - sin * y, sin * x + cos * y, 0.0).normalize()
        };
    }
}

/// Whoever stands about or talks moves the feet when turning by more than 15 degrees.
fn step_around(side: f32, state: &mut State, now: Moment, body: &Body<'_>) {
    const TO_THE_LEFT: Animation = Animation(367);
    const TO_THE_RIGHT: Animation = Animation(368);
    if matches!(state.now(), Animation::LOOK_LEFT | Animation::LOOK_RIGHT) {
        state.break_off(now, body);
    }
    let is_person = matches!(body.kind, Kind::Creature(stance) if stance.person);
    let stands = state.now() == Animation::PAUSE || is_spoken(state.now());
    if stands && is_person || state.now() == Animation::READY {
        state.once(if side > 0.0 { TO_THE_LEFT } else { TO_THE_RIGHT }, now, body);
    }
}
