//! Players for races and turrets. They know nothing but what the interface view shows, and can do nothing that a hand
//! couldn't do with stick, mouse and buttons.

use std::collections::BTreeMap;

use ke_frame::{Command, MinigameButton, MinigameObstacle, MinigameRider, MinigameView, ObjectId, StepInput};
use ke_math::{Vec2, Vec3};

/// Rides a swoop over the pads and around everything else, and shifts as soon as the gears allow it. When there is no way
/// around, it jumps.
pub fn race(ride: &MinigameView, step: usize) -> StepInput {
    let (here, middle) = (ride.player.place.position, ride.player.place.position.x - ride.offset.x);
    let sight = here.y..here.y + 150.0;
    let room = ride.player.radius + 2.0;
    let hits_other = |x: f32| {
        let others = ride.others.iter().filter(|other| !other.is_trigger && sight.contains(&other.place.position.y));
        others.into_iter().any(|other| (other.place.position.x - x).abs() < other.radius + room)
    };
    let hits_obstacle = |x: f32| {
        let obstacles =
            ride.obstacles.iter().filter(|obstacle| obstacle.max.y > sight.start && obstacle.min.y < sight.end);
        let is_low = |obstacle: &&MinigameObstacle| obstacle.min.z < here.z + 1.0 && obstacle.max.z > here.z - 1.0;
        obstacles.filter(is_low).any(|obstacle| (obstacle.min.x - room..obstacle.max.x + room).contains(&x))
    };
    let pads = ride
        .others
        .iter()
        .filter(|other| other.is_trigger)
        .map(|pad| pad.place.position)
        .filter(|pad| pad.y > here.y + 10.0);
    let pad = pads.min_by(|one, other| one.y.total_cmp(&other.y)).map_or(here.x, |pad| pad.x);
    let lanes = (-19..=19).map(|lane| middle + lane as f32).filter(|lane| !hits_other(*lane) && !hits_obstacle(*lane));
    let cost = |lane: &f32| (lane - pad).abs() + (lane - here.x).abs() * 0.2;
    let lane = lanes.min_by(|one, other| cost(one).total_cmp(&cost(other)));
    let steering = Vec2::new(((lane.unwrap_or(pad) - here.x) * 0.25).clamp(-1.0, 1.0), 0.0);
    // Four presses a second. One that comes too early does nothing.
    let shift = step.is_multiple_of(16).then_some(MinigameButton::Fire);
    let jump = (lane.is_none() && step % 16 == 8).then_some(MinigameButton::Jump);
    let commands = shift.into_iter().chain(jump).map(Command::Minigame).collect();
    StepInput { commands, steering, ..StepInput::default() }
}

/// Shoots at the enemy that is easiest to hit.
#[derive(Default)]
pub struct Gunner {
    /// Where the enemies go, without the trembling of their tracks.
    velocities: BTreeMap<ObjectId, Vec3>,
    /// Whether the button is still down.
    has_pressed: bool,
}

impl Gunner {
    pub fn shoot(&mut self, ride: &MinigameView) -> StepInput {
        let Some(gun) = ride.guns.first() else { return StepInput::default() };
        let mut best: Option<(f32, Vec2, f32)> = None;
        for enemy in ride.others.iter().filter(|enemy| enemy.hit_points > 0) {
            let velocity = self.velocities.entry(enemy.object).or_insert(enemy.velocity);
            *velocity = velocity.lerp(enemy.velocity, 0.2);
            let line = gun.place.turn.inverse()
                * (meeting(enemy, *velocity, gun.place.position, gun.bullet_speed) - gun.place.position);
            let distance = line.length();
            // How far the gun has to turn to the left and up, in degrees.
            let error = Vec2::new((-line.x).atan2(line.y), line.z.atan2(line.truncate().length())).map_degrees();
            let score = error.length() + distance * 0.02;
            if best.is_none_or(|(least, ..)| score < least) {
                best = Some((score, error, distance));
            }
        }
        let Some((_, error, distance)) = best else { return StepInput::default() };
        let mouse = Vec2::new(-error.x, error.y) * 8.0;
        let is_aimed = error.length() < (4.0 / distance).atan().to_degrees().max(0.5);
        self.has_pressed = is_aimed && gun.cooldown == 0.0 && !self.has_pressed;
        let fire = self.has_pressed.then_some(Command::Minigame(MinigameButton::Fire));
        StepInput { commands: fire.into_iter().collect(), mouse, ..StepInput::default() }
    }
}

/// Where a bullet that leaves now meets somebody who keeps going like this.
fn meeting(enemy: &MinigameRider, velocity: Vec3, from: Vec3, speed: f32) -> Vec3 {
    let mut point = enemy.place.position;
    for _ in 0..4 {
        point = enemy.place.position + velocity * (point.distance(from) / speed);
    }
    point
}

trait Degrees {
    fn map_degrees(self) -> Self;
}

impl Degrees for Vec2 {
    fn map_degrees(self) -> Self {
        Self::new(self.x.to_degrees(), self.y.to_degrees())
    }
}
