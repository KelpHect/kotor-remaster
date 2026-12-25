//! Shots: who fires when, and what becomes of the bullets.

use ke_formats::{Game, ResRef};
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup};
use ke_math::Vec3;

use super::Ride;
use super::body::Body;
use super::clips::{Cue, How};
use super::course::Course;
use super::gun::{self, Bullet, Target};
use super::react::call;
use crate::script::Ctx;

/// Fires all guns of the player that have cooled down (K1 0x0066dc50, 0x006daec0).
pub(super) fn fire(ctx: &mut Ctx<'_>) {
    let Some((ride, course)) = super::now(ctx) else { return };
    let player = ride.player.id;
    let mut shots = Vec::new();
    for gun in ride.player.guns.iter_mut().filter(|gun| gun.cooldown == 0.0) {
        let Some(bank) = ride.player.banks.get(&gun.bank) else { continue };
        gun.cooldown = bank.rate_of_fire;
        shots.push((gun.bank, shoot(&mut gun.body, course), bank.fire_sound));
    }
    for (bank, has_fired, sound) in shots {
        if has_fired {
            tell(ctx, player, bank);
        }
        play_sound(ctx, sound, SoundGroup::Default, None, LOUD);
    }
}

/// Lets a gun play its shot. The bullet leaves it at a mark of the clip. Whether it has that clip.
fn shoot(gun: &mut Body, course: &Course) -> bool {
    let has_fired = gun.play(course, "fire", How { once: true, ..How::default() });
    gun.play(course, "ready", How { queued: true, ..How::default() });
    has_fired
}

/// Lets somebody know that it shoots. In a race of K1 this is how the player shifts the gears (K1 0x006738d0).
fn tell(ctx: &mut Ctx<'_>, shooter: ObjectId, bank: u32) {
    if let Some(rider) = super::now(ctx).and_then(|(ride, _)| ride.rider_mut(shooter))
        && let Some(bank) = rider.banks.get(&bank)
    {
        rider.last.fired = bank.load.shot();
    }
    call(ctx, shooter, |scripts| scripts.on_fire);
}

/// Lets the guns of a rider do their part of a step: they go where the rider is now, their clips let bullets out, and those
/// of enemies aim and fire by themselves (K1 0x006db3d0).
pub(super) fn step(ctx: &mut Ctx<'_>, id: ObjectId) {
    let now = ctx.world.clock.step();
    let Some((ride, course)) = super::now(ctx) else { return };
    let target = ride.target(course);
    let is_player = id == ride.player.id;
    let Some(rider) = ride.rider_mut(id) else { return };
    let (bodies, banks, is_dead) = (&rider.bodies, &rider.banks, rider.is_dead);
    let (mut bullets, mut shots) = (Vec::new(), Vec::new());
    for gun in &mut rider.guns {
        let mut cues = Vec::new();
        gun.body.advance(course, now, &mut cues);
        let holder = bodies.iter().find(|body| body.id == gun.holder);
        if let Some(place) = holder.and_then(|body| body.hook_at(gun.node as usize)) {
            gun.body.go(place);
        }
        bullets.extend(cues.iter().filter_map(hook_of).map(|hook| (gun.body.id, hook)));
        gun.cool();
        if is_player || is_dead {
            continue;
        }
        let Some((bank, target)) = banks.get(&gun.bank).zip(target.as_ref()) else { continue };
        let Some((turn, is_aimed)) = gun::aim(gun.body.position, gun.body.turn, &bank.aim, target) else { continue };
        gun.body.turn = turn;
        if is_aimed && gun.cooldown == 0.0 {
            gun.cooldown = bank.rate_of_fire;
            shots.push((gun.bank, shoot(&mut gun.body, course), bank.fire_sound, gun.body.position));
        }
    }
    if is_dead {
        rider.guns.retain(|gun| !gun.body.is_gone());
    }
    for (gun, hook) in bullets {
        let_out(ctx, id, gun, &hook, target);
    }
    for (bank, has_fired, sound, place) in shots {
        if has_fired {
            tell(ctx, id, bank);
        }
        play_sound(ctx, sound, SoundGroup::MinigameEnemy, Some(place), LOUD);
    }
}

/// The node at which a bullet leaves the gun at a mark: `bullethook0` at `fire0`.
fn hook_of(cue: &Cue) -> Option<String> {
    let Cue::Mark(mark) = cue else { return None };
    let number = mark.get(..4).filter(|start| start.eq_ignore_ascii_case("fire")).and(mark.get(4..))?;
    Some(format!("bullethook{}", number.parse::<u32>().ok()?))
}

/// Makes a bullet at a node of a gun (K1 0x00673a40, K2 0x0083eb30).
fn let_out(ctx: &mut Ctx<'_>, shooter: ObjectId, gun: ObjectId, hook: &str, target: Option<Target>) {
    let (game, step) = (ctx.content.game(), ctx.world.clock.step());
    let Some(course) = ctx.content.course() else { return };
    let Some(ride) = ctx.world.minigame.ride.as_deref_mut() else { return };
    let is_player = shooter == ride.player.id;
    let player = ride.player.bodies.first().map(|body| body.turn).zip(Some(ride.player.speed));
    let Some(rider) = ride.rider(shooter) else { return };
    let Some(gun) = rider.guns.iter().find(|other| other.body.id == gun) else { return };
    let Some(bank) = rider.banks.get(&gun.bank) else { return };
    let Some((place, turn)) = gun.body.hook(course, hook) else { return };
    let mut load = bank.load;
    let turn = match (is_player, target, game) {
        // The player's bullets are faster by the player's own speed.
        (true, _, Game::K2) => {
            let (turn, speed) = player.unwrap_or((turn, 0.0));
            load.speed += speed;
            turn
        }
        (true, _, Game::K1) => turn,
        (false, Some(target), _) => {
            let order = if game == Game::K1 { [2, 1, 0] } else { [0, 1, 2] };
            gun::shoot_at(place, &bank.aim, &target, order, &mut ctx.world.random.minigames)
        }
        (false, None, _) => return,
    };
    if course.rig(load.model).is_none() {
        return;
    }
    let mut body = Body::new(course, ctx.world.objects.reserve(1), load.model, step, (place, turn));
    body.play(course, "ready", How::default());
    ride.bullets.push(Bullet { body, load, life: load.lifespan, shooter });
}

/// Lets the bullets fly on, and what is left of others burn out.
pub(super) fn fly(ride: &mut Ride, course: &Course, now: u64) {
    let mut cues = Vec::new();
    ride.bullets.retain_mut(|bullet| {
        let is_new = bullet.body.clips.are_new(now);
        bullet.body.advance(course, now, &mut cues);
        is_new || bullet.fly()
    });
    ride.blasts.retain_mut(|blast| {
        blast.advance(course, now, &mut cues);
        blast.clips.has(EXPLODE)
    });
}

/// The clip of a bullet that has hit something.
const EXPLODE: &str = "explode";

/// Lets a bullet burst where it has hit something, when its model can do that.
pub(super) fn burst(ride: &mut Ride, course: &Course, bullet: Bullet, point: Vec3, normal: Vec3) {
    let mut blast = bullet.body;
    if blast.play(course, EXPLODE, How { once: true, at_once: true, ..How::default() }) {
        blast.go((point, super::body::along(normal)));
        ride.blasts.push(blast);
    }
}

/// The full level of a sound.
pub(super) const LOUD: u8 = 127;

/// Plays a sound once, when there is one.
pub(super) fn play_sound(ctx: &mut Ctx<'_>, name: ResRef, group: SoundGroup, place: Option<Vec3>, volume: u8) {
    if !name.is_empty() {
        let sound = Sound { name, group, place, volume, reach: None, variance: None };
        ctx.output.sounds.push(SoundEvent::Play(sound));
    }
}
