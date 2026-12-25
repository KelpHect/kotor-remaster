use ke_formats::Game;
use ke_formats::area::MiniGamePlayer;
use ke_frame::StepInput;
use ke_math::{Quat, Vec2, Vec3};
use ke_reflect::Reflect;

use super::RideKind;
use super::body::Body;
use super::clips::STEP;
use super::course::Course;
use super::rider::Rider;
use super::steer::{Lean, Steering};

/// How the player rides, besides what everybody on a track has.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigamePilot")]
pub struct Pilot {
    /// How far the player is beside the track, in metres. At a turret these are the angles by which it is turned, in degrees.
    pub offset: Vec3,
    /// The place in the tunnel that its limits are measured from.
    pub origin: Vec3,
    /// How far the offset can go from there along each axis.
    pub tunnel: Vec3,
    /// The limits at the other end.
    pub tunnel_back: Vec3,
    /// Axes along which this isn't 0 have no limits.
    pub endless: Vec3,
    /// The speed that the scripts slow the player down to, in the unit of [`Rider::speed`].
    pub min_speed: f32,
    /// The speed that the player comes to by itself.
    pub max_speed: f32,
    /// By how much the speed changes in a second.
    pub acceleration: f32,
    /// How hard the player pulls to the side.
    pub lateral_acceleration: f32,
    /// K2: how fast a jump lifts the swoop. It falls without end, but the tunnel holds it.
    pub jump_speed: f32,
    /// The player has bumped into somebody in the step before, and gets no faster in this one.
    pub has_bumped: bool,
    /// What the camera of a turret hangs on.
    pub camera: Option<Body>,
    steering: Steering,
    lean: Lean,
    /// K1: where the hook of the track was a step before, and how fast it went.
    drift: (Vec3, Vec3),
}

/// How fast a jump turns into a fall, in metres per second and second (K2 0x00837960).
const FALL: f32 = 45.8;

impl Pilot {
    /// The player as the file has it (K1 0x006702f0, K2 0x00836350).
    pub(super) fn new(from: &MiniGamePlayer, lateral_acceleration: f32, camera: Option<Body>) -> Self {
        let speed = |value: f32| if value >= 0.0 { value } else { 100.0 };
        let gain = from.max_speed - from.min_speed;
        let acceleration = match from.acceleration_time {
            0.0 => gain,
            seconds if seconds > 0.0 => gain / seconds,
            _ => 0.0,
        };
        Self {
            offset: from.start,
            origin: from.start,
            tunnel: from.tunnel,
            tunnel_back: from.tunnel_back,
            endless: from.tunnel_is_infinite,
            min_speed: speed(from.min_speed),
            max_speed: speed(from.max_speed),
            acceleration: acceleration.max(0.0),
            lateral_acceleration,
            jump_speed: 0.0,
            has_bumped: false,
            camera,
            steering: Steering::default(),
            lean: Lean::default(),
            drift: (Vec3::ZERO, Vec3::ZERO),
        }
    }

    /// The least and the most that the offset can be.
    pub(super) fn limits(&self) -> [Vec3; 2] {
        let limit = |endless: f32, limit: f32| if endless == 0.0 { limit } else { f32::INFINITY };
        let [least, most] = [-self.origin - self.tunnel_back, self.origin + self.tunnel]
            .map(|limits| Vec3::from_array([0, 1, 2].map(|axis| limit(self.endless[axis], limits[axis]))));
        [-least, most]
    }

    /// Puts an offset between the limits of the tunnel. Angles without limits go round (K1 0x0066cb40).
    pub(super) fn held(&self, kind: RideKind, offset: Vec3) -> Vec3 {
        let [least, most] = self.limits();
        let mut held = offset;
        for axis in 0..3 {
            held[axis] = match offset[axis] {
                angle if self.endless[axis] != 0.0 && kind == RideKind::Turret && angle < 0.0 => angle + 360.0,
                angle if self.endless[axis] != 0.0 && kind == RideKind::Turret && angle > 359.0 => angle - 360.0,
                value if value > most[axis] => most[axis],
                value if value < least[axis] => least[axis],
                value => value,
            };
        }
        held
    }

    /// Where what is steered is, when the hook of the track is here (K1 0x00670c10).
    pub(super) fn seat(&self, kind: RideKind, (hook, turn): (Vec3, Quat)) -> (Vec3, Quat) {
        match kind {
            RideKind::Race => (hook + turn * self.offset, turn),
            RideKind::Turret => {
                let [x, y, z] = self.offset.to_array().map(f32::to_radians);
                (hook, turn * Quat::from_rotation_z(z) * Quat::from_rotation_x(x) * Quat::from_rotation_y(y))
            }
        }
    }

    /// Lets the player steer for a step: the speed comes nearer to its goal, and the offset goes where the player pulls it.
    /// Gives back the clip in which a swoop leans into its curve, when it is another one than before.
    pub(super) fn control(
        &mut self,
        player: &mut Rider,
        course: &Course,
        game: Game,
        input: &StepInput,
    ) -> Option<String> {
        let (kind, data) = (course.kind, &course.data);
        /// How many counts of the mouse turn a turret as fast as a key (K1 0x006227e0).
        const COUNTS: f32 = 20.0;
        let one = |of: Vec2| of.clamp(-Vec2::ONE, Vec2::ONE);
        let (keys, mouse) = (one(input.steering), one(input.mouse / COUNTS));
        let asked = match (kind, game) {
            // K2 0x007ac470. The mouse steers a swoop, too.
            (RideKind::Race, Game::K2) if mouse.x != 0.0 => Vec3::new(mouse.x, 0.0, 0.0),
            (RideKind::Race, _) => Vec3::new(keys.x, 0.0, 0.0),
            (RideKind::Turret, _) => Vec3::new(keys.y, 0.0, -keys.x),
        };
        let before = self.steering.position;
        self.steering = self.steering.step(asked, self.lateral_acceleration, course.movement());
        if kind == RideKind::Turret {
            // The file says which axis each direction of the mouse turns (K1 0x00671020).
            let axes =
                [(data.mouse.axis_x, data.mouse.flip_x, -mouse.x), (data.mouse.axis_y, data.mouse.flip_y, mouse.y)];
            for (axis, flips, value) in axes {
                if let Some(axis) = axis.checked_sub(1).filter(|axis| *axis < 3) {
                    let turn = value * STEP * course.movement();
                    self.steering.position[axis as usize] += if flips { -turn } else { turn };
                }
            }
        }
        let mut change = self.steering.position - before;
        self.speed_up(player, course);
        match (game, kind) {
            (Game::K1, _) if data.uses_inertia && player.has_started => {
                let drift = self.drift(player, course);
                self.steering.velocity += drift;
            }
            (Game::K2, RideKind::Race) => {
                change.z += self.jump_speed * STEP;
                self.jump_speed -= FALL * STEP;
            }
            _ => {}
        }
        let wanted = self.offset + change;
        self.offset = self.held(kind, wanted);
        if (game, kind) == (Game::K2, RideKind::Race) && (wanted.x - self.offset.x).abs() > 0.01 {
            self.steering.velocity.x = 0.0;
        }
        let leans = kind == RideKind::Race && (game == Game::K1 || self.lateral_acceleration != 0.0);
        if leans { self.lean.step(asked.x) } else { None }
    }

    /// Brings the speed nearer to its goal (K1 0x0066d640).
    fn speed_up(&mut self, player: &mut Rider, course: &Course) {
        if !std::mem::take(&mut self.has_bumped) && player.speed != self.max_speed {
            let change = self.acceleration * STEP;
            let speed = if player.speed < self.max_speed {
                (player.speed + change).min(self.max_speed)
            } else {
                (player.speed - change).max(self.max_speed)
            };
            self.set_speed(player, course, speed);
        }
    }

    /// Lets the player go at another speed. With every change K1 begins anew to watch how the track turns (K1 0x0066c6a0).
    pub(super) fn set_speed(&mut self, player: &mut Rider, course: &Course, speed: f32) {
        player.set_speed(course, speed);
        self.watch(player, course);
    }

    /// Notes where the hook of the track is.
    pub(super) fn watch(&mut self, player: &Rider, course: &Course) {
        self.drift.0 = player.hook(course).0;
    }

    /// What a curve of the track adds to the sideways speed of a swoop in K1: it goes on where the track went before
    /// (K1 0x0066cd30). Across the plane in which it can bump, nothing is added.
    fn drift(&mut self, player: &Rider, course: &Course) -> Vec3 {
        let (hook, turn) = player.hook(course);
        let velocity = (hook - self.drift.0) / STEP;
        let change = self.drift.1 - velocity;
        self.drift = (hook, velocity);
        let across = turn * bump_axis(course);
        turn.inverse() * (change - across * across.dot(change))
    }

    /// K2: puts the player back to the middle of the track, where it can't steer until a script lets it (K2 0x0083e820).
    pub(super) fn reset(&mut self, kind: RideKind) {
        (self.steering, self.lateral_acceleration) = (Steering::default(), 0.0);
        self.offset = self.held(kind, Vec3::ZERO);
    }

    /// K2: pushes the player to the side and up. How hard the player can steer afterwards depends on the push, too
    /// (K2 0x006f8ca0).
    pub(super) fn push(&mut self, force: Vec3) {
        self.steering.velocity.x = force.x;
        self.lateral_acceleration = force.x;
        self.jump_speed = force.z;
    }
}

/// The axis of the hook that stands on the plane in which riders push each other.
pub(super) fn bump_axis(course: &Course) -> Vec3 {
    match course.data.bump_plane {
        1 => Vec3::X,
        2 => Vec3::Y,
        3 => Vec3::Z,
        _ => Vec3::ZERO,
    }
}
