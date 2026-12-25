//! What bullets, obstacles and bumps do.
//!
//! Everybody can have a script for each of these events. It runs in place of what the game would do by itself, and can ask
//! for just that with an action such as `SWMG_OnDamage`.

use ke_formats::area::MiniGameScripts;
use ke_formats::{Game, ResRef};
use ke_frame::{ObjectId, SoundGroup};
use ke_math::Vec3;

use super::clips::How;
use super::field;
use super::fire::{LOUD, burst, play_sound};
use super::hit::{self, BUMP, Hit};
use super::pilot::bump_axis;
use super::rider::READY;
use super::{Ride, RideKind, now};
use crate::script::Ctx;

/// Runs the script that somebody or something has for an event. Whether there is one.
pub(super) fn call(ctx: &mut Ctx<'_>, id: ObjectId, script: fn(&MiniGameScripts) -> ResRef) -> bool {
    let Some((ride, course)) = now(ctx) else { return false };
    let script = ride.place(id).and_then(|place| course.scripts(place)).map(script).unwrap_or_default();
    if script.is_empty() {
        return false;
    }
    ctx.run(script, id);
    true
}

/// Gives a rider hit points or takes them (K1 0x0066e8e0).
pub(super) fn change_hit_points(ctx: &mut Ctx<'_>, id: ObjectId, change: i32) {
    let Some(rider) = now(ctx).and_then(|(ride, _)| ride.rider_mut(id)) else { return };
    rider.last.change = change;
    if !call(ctx, id, |scripts| scripts.on_damage) {
        take_damage(ctx, id);
    }
}

/// What a change of hit points does by itself (K1 0x0066e7a0).
pub(super) fn take_damage(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some((ride, _)) = now(ctx) else { return };
    let Some(rider) = ride.rider_mut(id) else { return };
    let change = rider.last.change;
    rider.hit_points = rider.hit_points.wrapping_add(change);
    if change >= 0 {
        rider.hit_points = rider.hit_points.min(rider.max_hit_points);
    } else if rider.hit_points > 0 {
        flinch(ctx, id);
    } else if !std::mem::replace(&mut rider.is_dead, true) && !call(ctx, id, |scripts| scripts.on_death) {
        die(ctx, id);
    }
}

/// Shows that something has hit a rider.
fn flinch(ctx: &mut Ctx<'_>, id: ObjectId) {
    let game = ctx.content.game();
    let Some((ride, course)) = now(ctx) else { return };
    ride.play_on(course, game, id, "damage", How { once: true, ..How::default() });
    ride.play_on(course, game, id, READY, How { queued: true, ..How::default() });
}

/// What the death of a rider does by itself: it stops, its models play their last clip and are gone (K1 0x0066e2a0).
pub(super) fn die(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some((ride, course)) = now(ctx) else { return };
    let is_player = id == ride.player.id;
    let Some(place) = ride.place(id) else { return };
    let Some(rider) = ride.rider_mut(id) else { return };
    rider.stop(course);
    rider.bodies.retain_mut(|body| body.die(course));
    rider.guns.retain_mut(|gun| gun.body.die(course));
    // Everybody else doesn't meet it any more.
    if let Some(place) = ride.enemies.iter().position(|enemy| enemy.id == id) {
        let wreck = ride.enemies.remove(place);
        ride.wrecks.push(wreck);
    }
    let sound = course.rider(place).map(|rider| rider.sounds.death).unwrap_or_default();
    // Pads play this sound when the player takes them.
    let volume = if sound.as_str() == "mgs_accelpad" { LOUD } else { 100 };
    play_sound(ctx, sound, group(is_player), None, volume);
}

/// What the sounds of a rider count as.
fn group(is_player: bool) -> SoundGroup {
    if is_player { SoundGroup::Default } else { SoundGroup::MinigameEnemy }
}

/// What a bullet does by itself to whoever it has hit: it hurts those that it is meant for (K1 0x0066c190).
pub(super) fn take_bullet(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some((ride, _)) = now(ctx) else { return };
    let is_player = id == ride.player.id;
    let is_rider = ride.rider(id).is_some();
    let Some(last) = ride.last(id) else { return };
    let (shot, point) = (last.shot, last.point);
    let kind = if is_player { 1 } else { 2 };
    if is_rider && shot.target & kind != 0 {
        change_hit_points(ctx, id, shot.damage.wrapping_neg());
    }
    play_sound(ctx, shot.sound, group(is_player), Some(point), LOUD);
}

/// What an obstacle does by itself to a rider: that is its end (K1 0x0066e5c0, K2 0x008353a0). Swoops of K2 only bounce off.
pub(super) fn crash(ctx: &mut Ctx<'_>, id: ObjectId) {
    let game = ctx.content.game();
    let Some((ride, _)) = now(ctx) else { return };
    if game == Game::K2 && ride.kind == RideKind::Race {
        return;
    }
    let Some(rider) = ride.rider_mut(id) else { return };
    if !std::mem::replace(&mut rider.is_dead, true) && !call(ctx, id, |scripts| scripts.on_death) {
        die(ctx, id);
    }
}

/// Finds out what has met on the way of this step (K1 0x006732f0, K2 0x0083a5b0).
pub(super) fn check(ctx: &mut Ctx<'_>) {
    let bullets = now(ctx).map(|(ride, _)| ride.bullets.iter().rev().map(|bullet| bullet.body.id).collect::<Vec<_>>());
    for bullet in bullets.unwrap_or_default() {
        check_bullet(ctx, bullet);
    }
    let count = now(ctx).map_or(0, |(ride, _)| ride.obstacles.len());
    for place in (0..count).rev() {
        check_obstacle(ctx, place);
    }
    // Whoever is pushed away from one can bump into the next one.
    for round in 0..3 {
        if !bump(ctx, round == 0) {
            break;
        }
    }
}

/// Lets a bullet hit the first that it has met: the player, then the enemies, then the obstacles.
fn check_bullet(ctx: &mut Ctx<'_>, id: ObjectId) {
    let game = ctx.content.game();
    let Some((ride, course)) = now(ctx) else { return };
    let Some(place) = ride.bullets.iter().position(|bullet| bullet.body.id == id) else { return };
    let bullet = &ride.bullets[place];
    let (from, to) = (bullet.body.before, bullet.body.position);
    // K1 has boxes for this, K2 takes all that is seen (K2 0x0098b534).
    let part = if game == Game::K1 { Some("hitbullet") } else { None };
    let riders = std::iter::once(&ride.player).chain(ride.enemies.iter().rev());
    let mut riders = riders.filter(|rider| rider.id != bullet.shooter);
    let met = riders.find_map(|rider| {
        let hit = rider.bodies.iter().find_map(|body| hit::meet(body, course, part, from, to))?;
        Some((rider.id, hit))
    });
    let met = met.or_else(|| {
        let mut obstacles = ride.obstacles.iter().rev();
        obstacles.find_map(|obstacle| Some((obstacle.id, hit::meet(&obstacle.body, course, part, from, to)?)))
    });
    let Some((target, hit)) = met else {
        let damage = bullet.load.damage;
        if field::meet(ctx, from, to, damage)
            && let Some((ride, _)) = now(ctx)
        {
            ride.bullets.remove(place);
        }
        return;
    };
    let bullet = ride.bullets.remove(place);
    let (shot, shooter) = (bullet.load.shot(), bullet.shooter);
    // Two areas of K2 have no bursts (K2 0x00839ad0).
    let is_quiet = game == Game::K2 && ["505ond", "module000"].contains(&ctx.world.module.name.as_str());
    if let Some((ride, course)) = now(ctx) {
        let Hit { point, normal, part } = hit;
        if let Some(last) = ride.last_mut(target) {
            (last.shot, last.shooter, last.part, last.point) = (shot, shooter, part, point);
        }
        if !is_quiet {
            burst(ride, course, bullet, point, normal);
        }
    }
    let is_obstacle = now(ctx).is_some_and(|(ride, _)| ride.rider(target).is_none());
    // Obstacles of K2 hear of it twice, and that is their end.
    for _ in 0..if game == Game::K2 && is_obstacle { 2 } else { 1 } {
        if !call(ctx, target, |scripts| scripts.on_hit_bullet) {
            take_bullet(ctx, target);
        }
    }
    if game == Game::K2
        && let Some((ride, _)) = now(ctx)
    {
        ride.obstacles.retain(|obstacle| obstacle.id != target);
    }
}

/// Lets the player run into an obstacle that its first model has met (K1 0x0066e6b0, K2 0x008354c0).
fn check_obstacle(ctx: &mut Ctx<'_>, place: usize) {
    let game = ctx.content.game();
    let Some((ride, course)) = now(ctx) else { return };
    let Some(body) = ride.player.bodies.first().filter(|_| !ride.player.is_dead) else { return };
    let Some(obstacle) = ride.obstacles.get_mut(place) else { return };
    if hit::meet(&obstacle.body, course, Some(BUMP), body.before, body.position).is_none() {
        return;
    }
    let (player, obstacle) = (ride.player.id, {
        obstacle.last.follower = ride.player.id;
        obstacle.id
    });
    ride.player.last.obstacle = obstacle;
    // In K2 the script of the obstacle takes the place of the player's.
    if game == Game::K2 && call(ctx, obstacle, |scripts| scripts.on_hit_follower) {
        return;
    }
    if !call(ctx, player, |scripts| scripts.on_hit_obstacle) {
        crash(ctx, player);
    }
    if game == Game::K1 {
        call(ctx, obstacle, |scripts| scripts.on_hit_follower);
    }
}

/// Lets the player bump into enemies and ride over what only triggers something. Those that aren't triggers push the player
/// away. Whether any did. Scripts hear only of the first round (K1 0x0066eda0, K2 0x008369f0).
fn bump(ctx: &mut Ctx<'_>, is_first: bool) -> bool {
    /// How much room there is after a push, in metres (K1 0x0073e798).
    const ROOM: f32 = 1.1;
    let game = ctx.content.game();
    let Some((ride, course)) = now(ctx) else { return false };
    let Some(body) = ride.player.bodies.first().filter(|_| !ride.player.is_dead) else { return false };
    let (path, across) = ([body.before, body.position], body.turn * bump_axis(course));
    let (player, radius, bump_damage) = (ride.player.id, ride.player.radius, ride.player.bump_damage);
    let enemies: Vec<ObjectId> = ride.enemies.iter().rev().map(|enemy| enemy.id).collect();
    let (mut push, mut bumps, mut damage) = (Vec3::ZERO, 0, 0);
    for id in enemies {
        let Some((ride, course)) = now(ctx) else { return false };
        let is_trigger = ride.place(id).is_some_and(|place| course.is_trigger(place));
        let Some(enemy) = ride.enemies.iter_mut().find(|enemy| enemy.id == id) else { continue };
        if !is_trigger && !course.data.does_bump {
            continue;
        }
        let Some(other) = enemy.bodies.first() else { break };
        let (reach, from) = (radius + enemy.radius, other.position);
        let has_met = match game {
            Game::K1 => hit::touch(path, [other.before, other.position], reach),
            Game::K2 => hit::cross(path, [other.before, other.position], reach),
        };
        if !has_met {
            continue;
        }
        if !is_trigger {
            // K1 pushes only along the plane in which the track lies.
            let lift = if game == Game::K1 { across * across.dot(from - path[1]) } else { Vec3::ZERO };
            let from = from - lift;
            push += from + (path[1] - from).normalize_or_zero() * (reach + ROOM) - path[1];
            bumps += 1;
        }
        if !is_first {
            continue;
        }
        if !is_trigger {
            damage = damage.max(enemy.bump_damage);
            if enemy.invulnerable <= 0.0 {
                enemy.invulnerable = enemy.invulnerability;
                enemy.shake_guns(course);
                flinch(ctx, id);
                change_hit_points(ctx, id, bump_damage.wrapping_neg());
            }
        }
        for (one, other) in [(player, id), (id, player)] {
            if let Some(last) = now(ctx).and_then(|(ride, _)| ride.last_mut(one)) {
                last.follower = other;
            }
            call(ctx, one, |scripts| scripts.on_hit_follower);
        }
    }
    if bumps == 0 {
        return false;
    }
    let Some((ride, course)) = now(ctx) else { return false };
    let Ride { kind, player: rider, pilot, .. } = ride;
    let offset = pilot.held(*kind, pilot.offset + push / bumps as f32);
    // The original takes metres beside the track for metres in the area here.
    let moved = offset - std::mem::replace(&mut pilot.offset, offset);
    rider.bodies.iter_mut().for_each(|body| body.position += moved);
    if rider.invulnerable > 0.0 {
        return true;
    }
    match game {
        Game::K1 => {
            pilot.set_speed(rider, course, pilot.min_speed);
            rider.invulnerable = rider.invulnerability;
        }
        Game::K2 => rider.invulnerable = rider.invulnerability * 2.0,
    }
    if is_first {
        pilot.has_bumped = true;
        rider.shake_guns(course);
        flinch(ctx, player);
        change_hit_points(ctx, player, damage.wrapping_neg());
    }
    true
}
