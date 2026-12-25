use ke_formats::Game;
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup, SoundId};
use ke_math::Quat;

use super::body::Body;
use super::clips::How;
use super::fire::LOUD;
use super::pilot::Pilot;
use super::react::call;
use super::rider::Rider;
use super::{Obstacle, Ride, RideKind, now};
use crate::globals::Global;
use crate::script::Ctx;

/// Makes the race or the turret of the area, when it has one, and starts it (K1 0x006723d0, 0x006714e0).
pub(super) fn open(ctx: &mut Ctx<'_>) {
    ctx.world.minigame.ride = None;
    let content = ctx.content;
    let Some((course, from)) = content.course().and_then(|course| Some((course, course.data.player.as_ref()?))) else {
        return;
    };
    let step = ctx.world.clock.step();
    let objects = &mut ctx.world.objects;
    let first = objects.reserve(course.count() as u32);
    let number = |place: usize| ObjectId::new(first.raw() + place as u32);
    let Some(player) = Rider::new(course, 0, first, objects, step) else { return };
    let camera = (course.kind == RideKind::Turret).then(|| {
        Body::new(course, objects.reserve(1), from.camera, step, player.hook(course)).steered(from.camera_rotates)
    });
    let place_of_obstacle = |place: usize| 1 + course.data.enemies.len() + place;
    let obstacles = course.obstacles.iter().enumerate().map(|(place, from)| {
        let id = number(place_of_obstacle(place));
        let mut body = Body::new(course, id, from.model, step, (from.position, Quat::IDENTITY));
        body.play(course, "ready", How::default());
        Obstacle { id, body, last: Default::default() }
    });
    ctx.world.minigame.ride = Some(Box::new(Ride {
        area: ctx.world.area.object,
        kind: course.kind,
        numbers: [first, number(course.count())],
        player,
        pilot: Pilot::new(from, course.data.lateral_acceleration, camera),
        enemies: Vec::new(),
        wrecks: Vec::new(),
        obstacles: obstacles.collect(),
        bullets: Vec::new(),
        blasts: Vec::new(),
        clip_range: [course.data.near_clip, course.data.far_clip],
        blur: None,
    }));
    load(ctx, first);
    if let Some((ride, _)) = now(ctx) {
        // What the script has said about the player's speed and tunnel gives way to the file.
        let camera = ride.pilot.camera.take();
        ride.pilot = Pilot::new(from, ride.pilot.lateral_acceleration, camera);
    }
    for place in 1..=course.data.enemies.len() {
        if let Some(enemy) = Rider::new(course, place, number(place), &mut ctx.world.objects, step)
            && let Some((ride, _)) = now(ctx)
        {
            ride.enemies.push(enemy);
            load(ctx, number(place));
        }
    }
    if content.game() == Game::K2 && course.kind == RideKind::Race {
        ctx.world.globals.set("FORFEIT_SWOOPRACE", Global::Boolean(false));
    }
    let Some((ride, course)) = now(ctx) else { return };
    ride.player.go(course, content.game());
    ride.pilot.watch(&ride.player, course);
    ride.enemies.iter_mut().rev().for_each(|enemy| enemy.go(course, content.game()));
    let name = course.data.music;
    if !name.is_empty() {
        let music = Sound { name, group: SoundGroup::Music, place: None, volume: LOUD, reach: None, variance: None };
        ctx.output.sounds.push(SoundEvent::Start(SoundId { owner: first, slot: 0 }, music));
    }
}

/// Gives a rider its guns and lets its first script run (K1 0x0066fff0).
fn load(ctx: &mut Ctx<'_>, id: ObjectId) {
    let step = ctx.world.clock.step();
    let Some(course) = ctx.content.course() else { return };
    let Some(ride) = ctx.world.minigame.ride.as_deref_mut() else { return };
    let Some(place) = ride.place(id) else { return };
    let Some(rider) = ride.rider_mut(id) else { return };
    rider.arm(course, place, &mut ctx.world.objects, step);
    if let Some(from) = course.rider(place) {
        ride.set_loops(id, from.loops);
    }
    call(ctx, id, |scripts| scripts.on_create);
}
