//! Swoop races and turrets. The player knows nothing of them but what the interface shows, and does nothing that a hand
//! couldn't do with stick, mouse and buttons.

use std::collections::BTreeMap;

use ke_frame::{Command, MinigameButton, MinigameObstacle, MinigameRider, MinigameView, ObjectId};
use ke_game::{Global, view};
use ke_math::{Vec2, Vec3};

use super::{Hands, Progress, Sight, Work, wait};

/// A line that lets the player ride a race to its end.
#[derive(Debug)]
pub(super) struct Race {
    highest_gear: i32,
    timeout: f32,
    /// How many steps the race has gone on, and the highest speed so far.
    steps: u32,
    top_speed: f32,
}

impl Race {
    pub(super) fn new(highest_gear: i32, timeout: f32) -> Self {
        Self { highest_gear, timeout, steps: 0, top_speed: 0.0 }
    }
}

impl Work for Race {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        let Some(ride) = ride(sight) else {
            return match self.steps {
                0 => wait(Err("no race begins".to_owned()), elapsed, self.timeout),
                _ => Progress::Done(format!("the highest speed was {:.0}", self.top_speed)),
            };
        };
        if elapsed >= self.timeout {
            return Progress::Failed("the race has no end".to_owned());
        }
        self.top_speed = self.top_speed.max(ride.speed);
        let gear = match sight.world.globals.get("min_race_gear") {
            Some(Global::Number(gear)) => i32::from(*gear),
            _ => 0,
        };
        steer(&ride, hands);
        // Four presses a second. One that comes too early does nothing.
        if gear < self.highest_gear && self.steps.is_multiple_of(16) {
            hands.give(Command::Minigame(MinigameButton::Fire));
        }
        self.steps += 1;
        Progress::Going
    }
}

/// The race or the fight at a turret that goes on.
fn ride(sight: Sight<'_>) -> Option<MinigameView> {
    view(sight.world, sight.content, sight.output).minigame
}

/// Steers a swoop over the pads and around everything else.
fn steer(ride: &MinigameView, hands: &mut Hands) {
    /// How far the player looks ahead, in metres.
    const SIGHT: f32 = 150.0;
    let (here, middle) = (ride.player.place.position, ride.player.place.position.x - ride.offset.x);
    let ahead = here.y..here.y + SIGHT;
    let room = ride.player.radius + 2.0;
    let hits_other = |x: f32| {
        let others = ride.others.iter().filter(|other| !other.is_trigger && ahead.contains(&other.place.position.y));
        others.into_iter().any(|other| (other.place.position.x - x).abs() < other.radius + room)
    };
    let hits_obstacle = |x: f32| {
        let near = ride.obstacles.iter().filter(|obstacle| obstacle.max.y > ahead.start && obstacle.min.y < ahead.end);
        let is_low = |obstacle: &&MinigameObstacle| obstacle.min.z < here.z + 1.0 && obstacle.max.z > here.z - 1.0;
        near.filter(is_low).any(|obstacle| (obstacle.min.x - room..obstacle.max.x + room).contains(&x))
    };
    let pads = ride.others.iter().filter(|other| other.is_trigger).map(|pad| pad.place.position);
    let pad = pads.filter(|pad| pad.y > here.y + 10.0).min_by(|a, b| a.y.total_cmp(&b.y));
    let pad = pad.map_or(here.x, |pad| pad.x);
    let lanes = (-19..=19_i8).map(|lane| middle + f32::from(lane));
    let free = lanes.filter(|lane| !hits_other(*lane) && !hits_obstacle(*lane));
    let cost = |lane: &f32| (lane - pad).abs() + (lane - here.x).abs() * 0.2;
    let lane = free.min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap_or(pad);
    hands.input.steering = Vec2::new(((lane - here.x) * 0.25).clamp(-1.0, 1.0), 0.0);
}

/// A line that lets the player shoot from a turret until the fight is over.
#[derive(Debug)]
pub(super) struct Turret {
    timeout: f32,
    /// Where the enemies go, without the trembling of their tracks.
    velocities: BTreeMap<ObjectId, Vec3>,
    /// Whether the button is still down.
    has_pressed: bool,
    shots: u32,
    has_begun: bool,
}

impl Turret {
    pub(super) fn new(timeout: f32) -> Self {
        Self { timeout, velocities: BTreeMap::new(), has_pressed: false, shots: 0, has_begun: false }
    }

    /// Turns to the enemy that is easiest to hit, and fires when the gun points at it.
    fn shoot(&mut self, ride: &MinigameView, hands: &mut Hands) {
        let Some(gun) = ride.guns.first() else { return };
        let mut best: Option<(f32, Vec2, f32)> = None;
        for enemy in ride.others.iter().filter(|enemy| enemy.hit_points > 0) {
            let velocity = self.velocities.entry(enemy.object).or_insert(enemy.velocity);
            *velocity = velocity.lerp(enemy.velocity, 0.2);
            let target = meeting(enemy, *velocity, gun.place.position, gun.bullet_speed);
            let line = gun.place.turn.inverse() * (target - gun.place.position);
            let distance = line.length();
            // How far the gun has to turn to the left and up, in degrees.
            let up = line.z.atan2(line.truncate().length());
            let error = Vec2::new((-line.x).atan2(line.y).to_degrees(), up.to_degrees());
            let score = error.length() + distance * 0.02;
            if best.is_none_or(|(least, ..)| score < least) {
                best = Some((score, error, distance));
            }
        }
        let Some((_, error, distance)) = best else { return };
        hands.input.mouse = Vec2::new(-error.x, error.y) * 8.0;
        let is_aimed = error.length() < (4.0 / distance).atan().to_degrees().max(0.5);
        self.has_pressed = is_aimed && gun.cooldown == 0.0 && !self.has_pressed;
        if self.has_pressed {
            self.shots += 1;
            hands.give(Command::Minigame(MinigameButton::Fire));
        }
    }
}

impl Work for Turret {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        let Some(ride) = ride(sight) else {
            return match self.has_begun {
                false => wait(Err("no fight at a turret begins".to_owned()), elapsed, self.timeout),
                true => Progress::Done(format!("{} shots", self.shots)),
            };
        };
        self.has_begun = true;
        if elapsed >= self.timeout {
            let left = ride.others.iter().filter(|enemy| enemy.hit_points > 0).count();
            return Progress::Failed(format!("{left} enemies are left after {} shots", self.shots));
        }
        self.shoot(&ride, hands);
        Progress::Going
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
