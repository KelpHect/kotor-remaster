//! Swoop races and turrets. The player knows nothing of them but what the interface shows, and does nothing that a hand
//! couldn't do with stick, mouse and buttons.

use std::collections::BTreeMap;

use ke_frame::{Command, MinigameButton, MinigameView, ObjectId};
use ke_game::{Clock, Global, movement, view};
use ke_math::{Vec2, Vec3};

use super::fight::{creatures, is_enemy};
use super::{Hands, Progress, Sight, Work, wait};

/// From which speed on the next gear can follow, from standing still up to the last one. The scripts of all races have the
/// same numbers.
const USED_UP: [f32; 5] = [-1.0, 60.0, 100.0, 150.0, 210.0];

/// A line that lets the player ride a race to its end.
#[derive(Debug)]
pub(super) struct Race {
    highest_gear: i32,
    timeout: f32,
    /// How many steps the race has gone on, and the highest speed so far.
    steps: u32,
    top_speed: f32,
    /// How far the swoop was beside the track a step before.
    offset: Vec3,
}

impl Race {
    pub(super) fn new(highest_gear: i32, timeout: f32) -> Self {
        Self { highest_gear, timeout, steps: 0, top_speed: 0.0, offset: Vec3::ZERO }
    }

    /// The track as it goes on from here.
    fn track(&mut self, ride: &MinigameView) -> Track {
        let own = (ride.offset - std::mem::replace(&mut self.offset, ride.offset)) * Clock::STEPS_PER_SECOND as f32;
        let (place, velocity) = (ride.player.place.position, ride.player.velocity);
        Track { middle: place - ride.offset, velocity: velocity - own, drift: own.x }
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
        steer(&ride, &self.track(&ride), hands);
        // The display shows when a gear is used up. Whoever shifts earlier loses what the pads have given him.
        let used_up = usize::try_from(gear).ok().and_then(|gear| USED_UP.get(gear));
        if used_up.is_some_and(|speed| ride.speed > *speed) && gear < self.highest_gear {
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

/// The track under a swoop.
#[derive(Clone, Copy, Debug)]
struct Track {
    /// Its middle where the swoop is now.
    middle: Vec3,
    /// How that goes on, in metres per second. Curves and slopes change it slowly.
    velocity: Vec3,
    /// How fast the swoop goes to the side of it.
    drift: f32,
}

/// Something on the way of a swoop.
#[derive(Clone, Copy, Debug)]
struct Gate {
    kind: GateKind,
    /// In how many seconds the swoop is there.
    time: f32,
    /// How far its middle is beside that of the track then.
    offset: f32,
    /// How far from there the swoop still touches it, in metres.
    reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateKind {
    /// It makes the swoop faster.
    Pad,
    /// A swoop of KOTOR 2 can jump over it.
    Low,
    /// The swoop has to pass beside it.
    High,
}

impl Gate {
    /// What it costs to pass it in a lane.
    fn cost(&self, lane: f32) -> f32 {
        let away = (lane - self.offset).abs();
        let is_met = away < self.reach;
        match self.kind {
            // The nearer to its middle the better, because that is where it is surely met.
            GateKind::Pad if is_met => -1.3 + 0.3 * away / self.reach,
            GateKind::Pad => 0.0,
            GateKind::Low if is_met => 1.5,
            GateKind::High if is_met => 10.0,
            GateKind::Low | GateKind::High => (self.reach + 2.0 - away).max(0.0) * 0.1,
        }
    }
}

/// What lies on the way in the next seconds, the nearest first.
fn gates(ride: &MinigameView, track: &Track) -> Vec<Gate> {
    /// How far the player looks ahead, in seconds.
    const SIGHT: f32 = 2.5;
    /// How much room he leaves beside things, in metres.
    const ROOM: f32 = 1.2;
    /// Barriers are lower than this, and masts are higher. A beam that is this high over the ground is no hindrance.
    const JUMP: f32 = 10.0;
    const BEAM: f32 = 2.5;
    let here = ride.player.place.position.y;
    let speed = track.velocity.y.max(20.0);
    let gate = |kind, time: f32, middle: f32, reach| Gate {
        kind,
        time,
        offset: middle - track.middle.x - track.velocity.x * time,
        reach,
    };
    let others = ride.others.iter().map(|other| {
        let time = (other.place.position.y - here) / (speed - other.velocity.y).max(1.0);
        let touch = other.radius + ride.player.radius;
        let below = track.middle.z + track.velocity.z * time - other.place.position.z;
        let (kind, reach) = if other.is_trigger {
            // Pads lie below the swoop, in KOTOR 2 so far that only their middle is any good.
            (GateKind::Pad, ((touch * touch - below * below).max(0.0).sqrt() * 0.6).max(0.8))
        } else {
            (GateKind::High, touch + ROOM)
        };
        // Some mines go from side to side, and may turn back at any time.
        let way = other.velocity.x * time;
        gate(kind, time, other.place.position.x + way, reach + way.abs() * 0.1)
    });
    let obstacles = ride.obstacles.iter().flat_map(|obstacle| {
        let (min, max) = (obstacle.min, obstacle.max);
        let [begin, end] = [min.y, max.y].map(|y| (y - here) / speed);
        let above = min.z - (track.middle.z + track.velocity.z * begin.max(0.0));
        let is_there = end > 0.0 && (-30.0..BEAM).contains(&above);
        let kind = if max.z - min.z < JUMP { GateKind::Low } else { GateKind::High };
        let (middle, reach) = ((min.x + max.x) / 2.0, (max.x - min.x) / 2.0 + ROOM);
        [begin.max(0.0), end].map(|time| gate(kind, time, middle, reach)).into_iter().filter(move |_| is_there)
    });
    let mut gates: Vec<Gate> = others.chain(obstacles).filter(|gate| (0.0..SIGHT).contains(&gate.time)).collect();
    gates.sort_by(|a, b| a.time.total_cmp(&b.time));
    gates
}

/// Steers a swoop so that it meets the most pads and nothing else: from thing to thing it tries every lane that can still be
/// reached, and goes for the first one of the best way. Where there is no way around something low, it jumps.
fn steer(ride: &MinigameView, track: &Track, hands: &mut Hands) {
    let (here, [least, most]) = (ride.offset.x, ride.limits.map(|limit| limit.x));
    let lane = |number: usize| least + number as f32 * 0.5;
    let lanes = 0..=((most - least).clamp(0.0, 100.0) * 2.0) as usize;
    // How far a swoop gets to the side in a time, from standing still to standing still. It pulls with about 300 m/s².
    let way = |time: f32| 75.0 * (time - 0.1).max(0.0).powi(2);
    let gates = gates(ride, track);
    // For every lane at the last gate: what the best way there costs, and the lane in which it passes the first one.
    let mut ways: Vec<(f32, f32)> = Vec::new();
    let mut before = 0.0;
    for gate in &gates {
        let next = lanes.clone().map(|number| {
            let x = lane(number);
            // Early and gentle ways are the best, because something can go wrong on the others.
            let effort = |from: f32, farthest: f32| {
                let share = (x - from).abs() / farthest;
                (share <= 1.0).then_some(share * share * 0.4)
            };
            let best = if ways.is_empty() {
                // It already goes to the side, which helps on one side and has to be stopped on the other.
                let time = (gate.time - 0.05).max(0.0);
                let pull = 75.0 * time * time - track.drift * track.drift / 1200.0;
                effort(here + track.drift * time / 2.0, pull.max(0.0) + 0.5).map(|cost| (cost, x))
            } else {
                let reached = way(gate.time - before) + 0.25;
                let last = ways.iter().enumerate();
                let last = last.filter_map(|(from, (cost, first))| Some((cost + effort(lane(from), reached)?, *first)));
                last.min_by(|a, b| a.0.total_cmp(&b.0))
            };
            best.map_or((f32::INFINITY, x), |(cost_before, first)| (cost_before + gate.cost(x), first))
        });
        ways = next.collect();
        before = gate.time;
    }
    let best = ways.iter().min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(cost, _)| cost.is_finite());
    let goal = best.map_or(here, |(_, first)| *first);
    // It lets go in time, so that it comes to rest in its lane.
    let pull = (goal - here) * 0.5 - track.drift * 0.07;
    hands.input.steering = Vec2::new(pull.clamp(-1.0, 1.0), 0.0);
    /// How long before something low it leaves the ground, in seconds.
    const LEAP: f32 = 0.3;
    let is_low =
        |gate: &Gate| gate.kind == GateKind::Low && gate.time < LEAP && (here - gate.offset).abs() < gate.reach;
    if ride.offset.z == ride.limits[0].z && gates.iter().any(is_low) {
        hands.give(Command::Minigame(MinigameButton::Jump));
    }
}

/// Somebody whom a turret can hit.
#[derive(Clone, Copy, Debug)]
struct Target {
    object: ObjectId,
    /// Where its middle is, and where that goes, in metres per second.
    place: Vec3,
    velocity: Vec3,
    /// How far beside the middle a bullet still hits, in metres.
    size: f32,
}

/// A line that lets the player shoot from a turret until the fight is over.
#[derive(Debug)]
pub(super) struct Turret {
    timeout: f32,
    /// Where the enemies go, without the trembling of their tracks.
    velocities: BTreeMap<ObjectId, Vec3>,
    /// Where those who walk on the ground were a step before.
    places: BTreeMap<ObjectId, Vec3>,
    /// Whether the button is still down.
    has_pressed: bool,
    shots: u32,
    has_begun: bool,
}

impl Turret {
    pub(super) fn new(timeout: f32) -> Self {
        Self {
            timeout,
            velocities: BTreeMap::new(),
            places: BTreeMap::new(),
            has_pressed: false,
            shots: 0,
            has_begun: false,
        }
    }

    /// Those who walk on the ground and whom one can see from the gun.
    fn walkers(&mut self, sight: Sight<'_>, gun: Vec3) -> Vec<Target> {
        let before = std::mem::take(&mut self.places);
        let Sight { world, content, .. } = sight;
        let mut walkers = Vec::new();
        for creature in creatures(sight).filter(|creature| !world.is_dead(creature.id()) && is_enemy(sight, creature)) {
            let (object, place) = (creature.id(), creature.position());
            self.places.insert(object, place);
            let way = place - before.get(&object).copied().unwrap_or(place);
            let middle = place + Vec3::Z;
            if movement::sees(world, content, gun, middle, [object, sight.leader()]) {
                walkers.push(Target {
                    object,
                    place: middle,
                    velocity: way * Clock::STEPS_PER_SECOND as f32,
                    size: 0.4,
                });
            }
        }
        walkers
    }

    /// Turns to the enemy that is easiest to hit, and fires when the gun points at it.
    fn shoot(&mut self, sight: Sight<'_>, ride: &MinigameView, hands: &mut Hands) {
        let Some(gun) = ride.guns.first() else { return };
        let riders = ride.others.iter().filter(|enemy| enemy.hit_points > 0);
        let riders = riders.map(|enemy| Target {
            object: enemy.object,
            place: enemy.place.position,
            velocity: enemy.velocity,
            size: 4.0,
        });
        let targets: Vec<Target> = riders.chain(self.walkers(sight, gun.place.position)).collect();
        let mut best: Option<(f32, Vec2, f32)> = None;
        for enemy in targets {
            let velocity = self.velocities.entry(enemy.object).or_insert(enemy.velocity);
            *velocity = velocity.lerp(enemy.velocity, 0.2);
            let target = meeting(enemy.place, *velocity, gun.place.position, gun.bullet_speed);
            let line = gun.place.turn.inverse() * (target - gun.place.position);
            let distance = line.length();
            // How far the gun has to turn to the left and up, in degrees.
            let up = line.z.atan2(line.truncate().length());
            let error = Vec2::new((-line.x).atan2(line.y).to_degrees(), up.to_degrees());
            let score = error.length() + distance * 0.02;
            if best.is_none_or(|(least, ..)| score < least) {
                best = Some((score, error, (enemy.size / distance).atan().to_degrees()));
            }
        }
        let Some((_, error, reach)) = best else { return };
        hands.input.mouse = Vec2::new(-error.x, error.y) * 8.0;
        let is_aimed = error.length() < reach.max(0.5);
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
        self.shoot(sight, &ride, hands);
        Progress::Going
    }
}

/// Where a bullet that leaves now meets somebody who keeps going like this.
fn meeting(place: Vec3, velocity: Vec3, from: Vec3, speed: f32) -> Vec3 {
    let mut point = place;
    for _ in 0..4 {
        point = place + velocity * (point.distance(from) / speed);
    }
    point
}
