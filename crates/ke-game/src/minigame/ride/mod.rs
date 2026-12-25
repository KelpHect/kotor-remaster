//! Races and turrets.
//!
//! The player rides along a track: a model with a clip that moves a hook, and everything hangs on that hook. In a race the
//! player steers beside it; at a turret only the guns turn. Enemies have tracks of their own. What it all means is up to the
//! scripts of the area: they shift the gears, push the swoop forward on a pad and decide who has won.
//!
//! The area file and the models say how the race is; [`Course`] joins them. What changes is in the [`Ride`].

mod body;
mod clips;
mod course;
mod field;
mod fire;
mod gun;
mod handlers;
mod hit;
mod open;
mod pilot;
mod react;
mod rider;
mod rig;
mod steer;
mod view;

use ke_formats::{Game, ResRef};
use ke_frame::{MinigameButton, ObjectId, StepInput};
use ke_reflect::Reflect;

use self::body::Body;
use self::clips::{Cue, How, STEP};
use self::gun::{Bullet, Target};
use self::pilot::Pilot;
use self::react::call;
use self::rider::{Last, Rider};
use crate::globals::Global;
use crate::module::Stage;
use crate::script::Ctx;

pub(crate) use self::course::{Course, Files};
pub(super) use self::handlers::register;

/// A race or a turret that goes on.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Ride {
    /// The area that it belongs to.
    area: ObjectId,
    kind: RideKind,
    /// The numbers of the player, the enemies and the obstacles, in the order of [`Course::count`]: the first, and the one
    /// after the last.
    numbers: [ObjectId; 2],
    player: Rider,
    pilot: Pilot,
    /// The enemies that scripts can count.
    enemies: Vec<Rider>,
    /// Enemies that play their last clip.
    wrecks: Vec<Rider>,
    obstacles: Vec<Obstacle>,
    bullets: Vec<Bullet>,
    /// Bullets that have hit something and burn out there.
    blasts: Vec<Body>,
    /// How near and how far the camera sees, in metres.
    clip_range: [f32; 2],
    /// How much of the picture before is left in the next one, when a script wants everything to blur.
    blur: Option<f32>,
}

/// What kind of game it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum RideKind {
    /// A swoop race.
    Race,
    /// A turret that defends a ship.
    Turret,
}

/// Something that stands on the track.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameObstacle")]
struct Obstacle {
    id: ObjectId,
    body: Body,
    last: Last,
}

/// The race or the turret of this area with what the files say about it.
fn now<'a>(ctx: &'a mut Ctx<'_>) -> Option<(&'a mut Ride, &'a Course)> {
    let course = ctx.content.course()?;
    Some((ctx.world.minigame.ride.as_deref_mut()?, course))
}

/// Lets a step go by. When the party has just arrived where there is a race or a turret, it begins, and that before the
/// scripts for the player's arrival (K1 0x006227e0, 0x006735d0).
pub(super) fn step(ctx: &mut Ctx<'_>, input: &StepInput) {
    let world = &*ctx.world;
    if world.module.stage != Stage::Open {
        return;
    }
    if world.minigame.ride.as_ref().map(|ride| ride.area) != Some(world.area.object) {
        open::open(ctx);
    }
    let (step, is_paused, game) = (ctx.world.clock.step(), ctx.world.clock.is_paused(), ctx.content.game());
    let Some((ride, course)) = now(ctx) else { return };
    if is_paused {
        return ride.hold(step);
    }
    if let Some(lean) = ride.pilot.control(&mut ride.player, course, game, input) {
        let player = ride.player.id;
        ride.play_on(course, game, player, &lean, How { in_step: true, ..How::default() });
    }
    let riders: Vec<ObjectId> = ride.riders().map(|rider| rider.id).collect();
    for rider in riders {
        advance(ctx, rider);
        fire::step(ctx, rider);
    }
    let Some((ride, course)) = now(ctx) else { return };
    fire::fly(ride, course, step);
    ride.wrecks.retain(|wreck| !wreck.bodies.is_empty() || !wreck.guns.is_empty());
    advance_obstacles(ctx);
    live(ctx);
    if now(ctx).is_some_and(|(ride, _)| ride.player.has_started) {
        react::check(ctx);
    }
}

/// Presses a button. While the time stands still, only the one to give up does something.
pub(crate) fn press(ctx: &mut Ctx<'_>, button: MinigameButton) {
    let (game, is_paused) = (ctx.content.game(), ctx.world.clock.is_paused());
    let Some((ride, _)) = now(ctx) else { return };
    let (kind, player) = (ride.kind, ride.player.id);
    match (button, game, kind) {
        // K2 0x007b12c0. The scripts of the race see to the rest.
        (MinigameButton::GiveUp, Game::K2, RideKind::Race) if is_paused => {
            ctx.world.globals.set("GBL_QUIT_SWOOP", Global::Boolean(true));
            ctx.world.clock.set_paused(false);
        }
        (MinigameButton::GiveUp, ..) => {}
        _ if is_paused => {}
        // K2 0x00838e10, 0x00838ec0.
        (MinigameButton::Fire, Game::K2, RideKind::Race) => drop(call(ctx, player, |scripts| scripts.on_accelerate)),
        (MinigameButton::Jump, Game::K2, RideKind::Race) => drop(call(ctx, player, |scripts| scripts.on_brake)),
        _ => fire::fire(ctx),
    }
}

/// Lets the clips of a rider go on and moves it with its track.
fn advance(ctx: &mut Ctx<'_>, id: ObjectId) {
    let step = ctx.world.clock.step();
    let Some((ride, course)) = now(ctx) else { return };
    let mut cues = Vec::new();
    if ride.player.id == id {
        let Ride { kind, player, pilot, .. } = ride;
        player.advance(course, step, |hook| pilot.seat(*kind, hook), &mut cues);
        let hook = player.hook(course);
        let place = pilot.seat(*kind, hook);
        if let Some(camera) = &mut pilot.camera {
            camera.advance(course, step, &mut Vec::new());
            camera.go(if camera.is_steered { place } else { hook });
        }
    } else if let Some(rider) = ride.rider_mut(id) {
        rider.advance(course, step, |hook| hook, &mut cues);
    }
    for (model, cue) in cues {
        hear(ctx, id, model, cue);
    }
}

/// Something happened in a clip (K1 0x0066fe50).
fn hear(ctx: &mut Ctx<'_>, id: ObjectId, model: ResRef, cue: Cue) {
    let Some((ride, course)) = now(ctx) else { return };
    match cue {
        Cue::Round => {
            let Some(rider) = ride.rider(id) else { return };
            let (loops, speed) = (rider.loops, rider.speed);
            if loops != -1 {
                ride.set_loops(id, loops.wrapping_sub(1));
                ride.set_speed(course, id, speed);
            }
            call(ctx, id, |scripts| scripts.on_track_loop);
        }
        Cue::Mark(mark) => {
            let is_for_scripts = mark.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("custom_"));
            if let Some(last) = ride.last_mut(id).filter(|_| is_for_scripts) {
                (last.event, last.event_model) = (mark[7..].into(), model);
                call(ctx, id, |scripts| scripts.on_animation_event);
            }
        }
    }
}

fn advance_obstacles(ctx: &mut Ctx<'_>) {
    let step = ctx.world.clock.step();
    let Some((ride, course)) = now(ctx) else { return };
    let (mut cues, mut heard) = (Vec::new(), Vec::new());
    for Obstacle { id, body, .. } in &mut ride.obstacles {
        body.advance(course, step, &mut cues);
        heard.extend(cues.drain(..).map(|cue| (*id, body.model, cue)));
    }
    for (id, model, cue) in heard {
        hear(ctx, id, model, cue);
    }
}

/// Lets everybody's script for every step run, the last ones first (K1 0x006735d0).
fn live(ctx: &mut Ctx<'_>) {
    let Some((ride, _)) = now(ctx) else { return };
    let enemies = ride.enemies.iter().rev().map(|enemy| enemy.id);
    let riders: Vec<ObjectId> = std::iter::once(ride.player.id).chain(enemies).collect();
    let obstacles: Vec<ObjectId> = ride.obstacles.iter().rev().map(|obstacle| obstacle.id).collect();
    for id in riders {
        call(ctx, id, |scripts| scripts.on_heartbeat);
        if let Some(rider) = now(ctx).and_then(|(ride, _)| ride.rider_mut(id)) {
            rider.invulnerable = (rider.invulnerable - STEP).max(0.0);
        }
    }
    for id in obstacles {
        call(ctx, id, |scripts| scripts.on_heartbeat);
    }
}

impl Ride {
    /// Whether a number belongs to somebody or something here, even when that is gone. Scripts that they have started go on
    /// then: the original finds another object under the same number.
    pub(crate) fn has_number(&self, id: ObjectId) -> bool {
        (self.numbers[0]..self.numbers[1]).contains(&id)
    }

    /// The place of a number in the order of [`Course::count`].
    fn place(&self, id: ObjectId) -> Option<usize> {
        self.has_number(id).then(|| (id.raw() - self.numbers[0].raw()) as usize)
    }

    fn riders(&self) -> impl Iterator<Item = &Rider> {
        std::iter::once(&self.player).chain(&self.enemies).chain(&self.wrecks)
    }

    /// The player or an enemy, as long as anything of it is seen.
    fn rider(&self, id: ObjectId) -> Option<&Rider> {
        self.riders().find(|rider| rider.id == id && (!rider.bodies.is_empty() || id == self.player.id))
    }

    fn rider_mut(&mut self, id: ObjectId) -> Option<&mut Rider> {
        let others = self.enemies.iter_mut().chain(&mut self.wrecks);
        std::iter::once(&mut self.player).chain(others).find(|rider| rider.id == id)
    }

    fn obstacle(&self, id: ObjectId) -> Option<&Obstacle> {
        self.obstacles.iter().find(|obstacle| obstacle.id == id)
    }

    /// What last happened to somebody or something.
    fn last(&self, id: ObjectId) -> Option<&Last> {
        self.rider(id).map(|rider| &rider.last).or_else(|| self.obstacle(id).map(|obstacle| &obstacle.last))
    }

    fn last_mut(&mut self, id: ObjectId) -> Option<&mut Last> {
        if let Some(obstacle) = self.obstacles.iter().position(|obstacle| obstacle.id == id) {
            return Some(&mut self.obstacles[obstacle].last);
        }
        self.rider_mut(id).map(|rider| &mut rider.last)
    }

    /// The model that a rider or an obstacle has its name from.
    fn model_of(&self, id: ObjectId) -> Option<ResRef> {
        let rider = self.rider(id).map(|rider| rider.track.model);
        rider.or_else(|| self.obstacle(id).map(|obstacle| obstacle.body.model))
    }

    /// Ends a clip on all that is seen of somebody or something.
    fn end_on(&mut self, course: &Course, id: ObjectId, clip: &str) {
        let end = |body: &mut Body| {
            if let Some(rig) = course.rig(body.model) {
                body.clips.stop(rig, clip);
            }
        };
        if let Some(rider) = self.rider_mut(id) {
            rider.bodies.iter_mut().for_each(end);
        }
        self.obstacles.iter_mut().filter(|obstacle| obstacle.id == id).for_each(|obstacle| end(&mut obstacle.body));
    }

    /// Plays a clip on all that is seen of somebody or something. In K2 the camera of a turret belongs to the player, too
    /// (K1 0x0066d550, K2 0x00835db0).
    fn play_on(&mut self, course: &Course, game: Game, id: ObjectId, clip: &str, how: How) {
        if let Some(rider) = self.rider_mut(id) {
            rider.play(course, clip, how);
        }
        if let Some(obstacle) = self.obstacles.iter_mut().find(|obstacle| obstacle.id == id) {
            obstacle.body.play(course, clip, how);
        }
        if let Some(camera) = self.pilot.camera.as_mut().filter(|_| game == Game::K2 && id == self.player.id) {
            camera.play(course, clip, how);
        }
    }

    /// Lets a rider go at another speed.
    fn set_speed(&mut self, course: &Course, id: ObjectId, speed: f32) {
        if id == self.player.id {
            self.pilot.set_speed(&mut self.player, course, speed);
        } else if let Some(rider) = self.rider_mut(id) {
            rider.set_speed(course, speed);
        }
    }

    /// Changes how many rounds a rider goes. Enemies go one or never stop (K1 0x0066cf20, 0x0066d090).
    fn set_loops(&mut self, id: ObjectId, loops: i32) {
        let is_allowed = if id == self.player.id { loops > -2 && loops != 0 } else { loops == 1 || loops == -1 };
        if let Some(rider) = self.rider_mut(id).filter(|_| is_allowed) {
            rider.loops = loops;
        }
    }

    /// What enemies aim at.
    fn target(&self, course: &Course) -> Option<Target> {
        let body = self.player.bodies.first()?;
        let offset = course.data.player.as_ref()?.target;
        Some(Target { position: body.position, turn: body.turn, offset, radius: self.player.radius })
    }

    /// Holds everything as it is for a step.
    fn hold(&mut self, step: u64) {
        let Self { player, pilot, enemies, wrecks, obstacles, bullets, blasts, .. } = self;
        for rider in std::iter::once(player).chain(enemies).chain(wrecks) {
            let guns = rider.guns.iter_mut().map(|gun| &mut gun.body);
            let bodies = std::iter::once(&mut rider.track).chain(&mut rider.bodies).chain(guns);
            bodies.for_each(|body| body.clips.hold(step));
        }
        let others = obstacles.iter_mut().map(|obstacle| &mut obstacle.body);
        let others = others.chain(bullets.iter_mut().map(|bullet| &mut bullet.body)).chain(blasts);
        others.chain(&mut pilot.camera).for_each(|body| body.clips.hold(step));
    }
}
