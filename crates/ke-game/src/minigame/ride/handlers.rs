//! The script actions of races and turrets.
//!
//! An action that names something which isn't there answers 0 or nothing and does nothing.

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::Ability;
use ke_script::{Action, Text};

use super::clips::How;
use super::gun::Bank;
use super::pilot::Pilot;
use super::rider::{Last, Rider, Tone};
use super::{Ride, now, react};
use crate::object::by_rules;
use crate::script::{Ctx, Table};

pub(in crate::minigame) fn register(table: &mut Table) {
    who(table);
    riders(table);
    player(table);
    guns(table);
    sounds(table);
    table.add(Action::SWMG_PlayAnimation, play_animation);
    table.add(Action::SWMG_RemoveAnimation, remove_animation);
    // Each does what would have happened without a script (K1 0x005cba20).
    table.add(Action::SWMG_OnBulletHit, |ctx: &mut Ctx<'_>| react::take_bullet(ctx, ctx.caller()));
    table.add(Action::SWMG_OnObstacleHit, |ctx: &mut Ctx<'_>| react::crash(ctx, ctx.caller()));
    table.add(Action::SWMG_OnDamage, |ctx: &mut Ctx<'_>| react::take_damage(ctx, ctx.caller()));
    table.add(Action::SWMG_OnDeath, |ctx: &mut Ctx<'_>| react::die(ctx, ctx.caller()));
    table.add(Action::SWMG_GetLastEvent, |ctx: &mut Ctx<'_>| last(ctx, |last| Text::from(last.event.as_ref())));
    table.add(Action::SWMG_GetLastEventModelName, |ctx: &mut Ctx<'_>| {
        let model = last(ctx, |last| last.event_model)?;
        name_of(ctx, model)
    });
    // Without an object that runs the script these are -1 (K1 0x005cb870).
    let number = |ctx: &mut Ctx<'_>, of: fn(&Last) -> i32| last(ctx, of).unwrap_or(-1);
    table.add(Action::SWMG_GetLastBulletHitDamage, move |ctx: &mut Ctx<'_>| number(ctx, |last| last.shot.damage));
    table.add(Action::SWMG_GetLastBulletHitTarget, move |ctx: &mut Ctx<'_>| number(ctx, |last| last.shot.target));
    table.add(Action::SWMG_GetLastBulletFiredDamage, move |ctx: &mut Ctx<'_>| number(ctx, |last| last.fired.damage));
    table.add(Action::SWMG_GetLastBulletFiredTarget, move |ctx: &mut Ctx<'_>| number(ctx, |last| last.fired.target));
    table.add(Action::SWMG_GetLastBulletHitPart, |ctx: &mut Ctx<'_>| last(ctx, |last| Text::from(last.part.as_ref())));
    table.add(Action::SWMG_GetLastHPChange, |ctx: &mut Ctx<'_>| last(ctx, |last| last.change));
    table.add(Action::SWMG_GetLastBulletHitShooter, |ctx: &mut Ctx<'_>| last_one(ctx, |last| last.shooter));
    table.add(Action::SWMG_GetLastFollowerHit, |ctx: &mut Ctx<'_>| last_one(ctx, |last| last.follower));
    table.add(Action::SWMG_GetLastObstacleHit, |ctx: &mut Ctx<'_>| last_one(ctx, |last| last.obstacle));
}

/// What the object that runs the script remembers.
fn last<T>(ctx: &mut Ctx<'_>, of: impl Fn(&Last) -> T) -> Option<T> {
    let caller = ctx.caller();
    now(ctx).and_then(|(ride, _)| ride.last(caller)).map(of)
}

/// The same for somebody or something, unless that is gone (K1 0x0066c130, 0x0066c160, 0x0066cb10).
fn last_one(ctx: &mut Ctx<'_>, of: impl Fn(&Last) -> ObjectId) -> Option<ObjectId> {
    let id = last(ctx, of)?;
    now(ctx).filter(|(ride, _)| ride.last(id).is_some()).map(|_| id)
}

/// Who is who.
fn who(table: &mut Table) {
    table.add(Action::SWMG_GetPlayer, |ctx: &mut Ctx<'_>| player_of(ctx).map(|player| player.id));
    table.add(Action::SWMG_GetEnemyCount, |ctx: &mut Ctx<'_>| now(ctx).map(|(ride, _)| ride.enemies.len() as i32));
    table.add(Action::SWMG_GetEnemy, |ctx: &mut Ctx<'_>, number: i32| {
        let (ride, _) = now(ctx)?;
        ride.enemies.get(usize::try_from(number).ok()?).map(|enemy| enemy.id)
    });
    table.add(Action::SWMG_GetObstacleCount, |ctx: &mut Ctx<'_>| now(ctx).map(|(ride, _)| ride.obstacles.len() as i32));
    table.add(Action::SWMG_GetObstacle, |ctx: &mut Ctx<'_>, number: i32| {
        let (ride, _) = now(ctx)?;
        ride.obstacles.get(usize::try_from(number).ok()?).map(|obstacle| obstacle.id)
    });
    // Riders are called like their track, obstacles like their model (K1 0x0066cad0).
    table.add(Action::SWMG_GetObjectName, |ctx: &mut Ctx<'_>, id: ObjectId| {
        let (ride, _) = now(ctx)?;
        let model = ride.model_of(id)?;
        name_of(ctx, model)
    });
    table.add(Action::SWMG_GetObjectByName, |ctx: &mut Ctx<'_>, name: Text| {
        let game = ctx.content.game();
        let (ride, course) = now(ctx)?;
        let all = ride.obstacles.iter().map(|obstacle| (obstacle.id, obstacle.body.model));
        let mut all = all.chain(ride.riders().map(|rider| (rider.id, rider.track.model)));
        let is_it = |model| course.name(model).is_some_and(|own| is_same(game, own.as_bytes(), name.as_bytes()));
        all.find(|(_, model)| is_it(*model)).map(|(id, _)| id)
    });
    let is = |ctx: &mut Ctx<'_>, id: ObjectId, what: fn(&Ride, ObjectId) -> bool| {
        now(ctx).is_some_and(|(ride, _)| what(ride, id))
    };
    table.add(Action::SWMG_IsFollower, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        is(ctx, id, |ride, id| ride.rider(id).is_some())
    });
    table.add(Action::SWMG_IsPlayer, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        is(ctx, id, |ride, id| ride.player.id == id)
    });
    table.add(Action::SWMG_IsEnemy, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        is(ctx, id, |ride, id| ride.player.id != id && ride.rider(id).is_some())
    });
    table.add(Action::SWMG_IsObstacle, move |ctx: &mut Ctx<'_>, id: ObjectId| {
        is(ctx, id, |ride, id| ride.obstacle(id).is_some())
    });
    table.add(Action::SWMG_IsTrigger, |ctx: &mut Ctx<'_>, id: ObjectId| {
        now(ctx).is_some_and(|(ride, course)| {
            ride.rider(id).is_some() && ride.place(id).is_some_and(|place| course.is_trigger(place))
        })
    });
    table.k2(Action::SWMG_DestroyMiniGameObject, |ctx: &mut Ctx<'_>, id: ObjectId| {
        if let Some((ride, _)) = now(ctx) {
            ride.obstacles.retain(|obstacle| obstacle.id != id);
        }
    });
}

/// The player, as long as anything of it is seen.
fn player_of<'a>(ctx: &'a mut Ctx<'_>) -> Option<&'a mut Rider> {
    now(ctx).map(|(ride, _)| &mut ride.player).filter(|player| !player.bodies.is_empty())
}

/// The name that a model has in its file. Scripts compare it.
fn name_of(ctx: &Ctx<'_>, model: ResRef) -> Option<Text> {
    ctx.content.course()?.name(model).map(Text::from)
}

/// Whether two names are the same. K1 looks at capital letters (K1 0x0066bfb0, K2 0x00832eb0).
pub(super) fn is_same(game: Game, one: &[u8], other: &[u8]) -> bool {
    match game {
        Game::K1 => one == other,
        Game::K2 => one.eq_ignore_ascii_case(other),
    }
}

/// What the player and the enemies have in common.
fn riders(table: &mut Table) {
    fn get<T>(ctx: &mut Ctx<'_>, id: ObjectId, of: impl FnOnce(&Rider) -> T) -> Option<T> {
        now(ctx).and_then(|(ride, _)| ride.rider(id)).map(of)
    }
    fn set(ctx: &mut Ctx<'_>, id: ObjectId, change: impl FnOnce(&mut Rider)) {
        now(ctx).and_then(|(ride, _)| ride.rider_mut(id)).map(change);
    }
    table.add(Action::SWMG_GetHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId| get(ctx, id, |rider| rider.hit_points));
    table.add(Action::SWMG_GetMaxHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId| {
        get(ctx, id, |rider| rider.max_hit_points)
    });
    // Hit points can only be set to more than 0 (K1 0x0066c900, 0x0066c950).
    table.add(Action::SWMG_SetFollowerHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId, value: i32| {
        set(ctx, id, |rider| rider.hit_points = if value > 0 { value } else { rider.hit_points });
    });
    table.add(Action::SWMG_SetMaxHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId, value: i32| {
        set(ctx, id, |rider| rider.max_hit_points = if value > 0 { value } else { rider.max_hit_points });
    });
    table.add(Action::SWMG_AdjustFollowerHitPoints, |ctx: &mut Ctx<'_>, id: ObjectId, change: i32| {
        react::change_hit_points(ctx, id, change);
    });
    table.add(Action::SWMG_GetSphereRadius, |ctx: &mut Ctx<'_>, id: ObjectId| get(ctx, id, |rider| rider.radius));
    table.add(Action::SWMG_SetSphereRadius, |ctx: &mut Ctx<'_>, id: ObjectId, value: f32| {
        set(ctx, id, |rider| rider.radius = if value >= 0.0 { value } else { rider.radius });
    });
    table.add(Action::SWMG_GetNumLoops, |ctx: &mut Ctx<'_>, id: ObjectId| get(ctx, id, |rider| rider.loops));
    table.add(Action::SWMG_SetNumLoops, |ctx: &mut Ctx<'_>, id: ObjectId, loops: i32| {
        if let Some((ride, _)) = now(ctx) {
            ride.set_loops(id, loops);
        }
    });
    table.add(Action::SWMG_GetPosition, |ctx: &mut Ctx<'_>, id: ObjectId| get(ctx, id, Rider::position));
    table.k2(Action::SWMG_GetTrackPosition, |ctx: &mut Ctx<'_>, id: ObjectId| {
        get(ctx, id, |rider| rider.track.position)
    });
    table.add(Action::SWMG_GetIsInvulnerable, |ctx: &mut Ctx<'_>, id: ObjectId| {
        get(ctx, id, |rider| rider.invulnerable > 0.0)
    });
    table.add(Action::SWMG_StartInvulnerability, |ctx: &mut Ctx<'_>, id: ObjectId| {
        set(ctx, id, |rider| rider.invulnerable = rider.invulnerability);
    });
    // These two work for enemies as well.
    table.add(Action::SWMG_GetPlayerInvincibility, |ctx: &mut Ctx<'_>, id: ObjectId| {
        get(ctx, id, |rider| rider.invulnerability)
    });
    table.add(Action::SWMG_SetPlayerInvincibility, |ctx: &mut Ctx<'_>, id: ObjectId, value: f32| {
        set(ctx, id, |rider| rider.invulnerability = if value >= 0.0 { value } else { rider.invulnerability });
    });
}

/// How the player rides and what the camera sees.
fn player(table: &mut Table) {
    fn get<T>(ctx: &mut Ctx<'_>, of: impl FnOnce(&Pilot) -> T) -> Option<T> {
        now(ctx).filter(|(ride, _)| !ride.player.bodies.is_empty()).map(|(ride, _)| of(&ride.pilot))
    }
    fn set(ctx: &mut Ctx<'_>, change: impl FnOnce(&mut Pilot)) {
        let ride = now(ctx).map(|(ride, _)| ride).filter(|ride| !ride.player.bodies.is_empty());
        ride.map(|ride| &mut ride.pilot).map(change);
    }
    /// Speeds of K1 can't be below 0 (K1 0x0066cf40, 0x0066cf70, 0x0066cfa0, K2 0x00838240, 0x008382d0).
    fn speed(ctx: &Ctx<'_>, new: f32, old: f32) -> f32 {
        if ctx.content.game() == Game::K2 || new >= 0.0 { new } else { old }
    }
    table.add(Action::SWMG_GetPlayerSpeed, |ctx: &mut Ctx<'_>| player_of(ctx).map(|player| player.speed));
    table.add(Action::SWMG_SetPlayerSpeed, |ctx: &mut Ctx<'_>, value: f32| {
        if let Some((ride, course)) = now(ctx) {
            ride.pilot.set_speed(&mut ride.player, course, value);
        }
    });
    table.add(Action::SWMG_GetPlayerMinSpeed, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.min_speed));
    table.add(Action::SWMG_GetPlayerMaxSpeed, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.max_speed));
    table.add(Action::SWMG_GetPlayerAccelerationPerSecond, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.acceleration));
    table.add(Action::SWMG_SetPlayerMinSpeed, |ctx: &mut Ctx<'_>, value: f32| {
        let value = get(ctx, |pilot| pilot.min_speed).map(|old| speed(ctx, value, old));
        set(ctx, |pilot| pilot.min_speed = value.unwrap_or_default());
    });
    table.add(Action::SWMG_SetPlayerMaxSpeed, |ctx: &mut Ctx<'_>, value: f32| {
        set(ctx, |pilot| pilot.max_speed = if value >= 0.0 { value } else { pilot.max_speed });
    });
    table.add(Action::SWMG_SetPlayerAccelerationPerSecond, |ctx: &mut Ctx<'_>, value: f32| {
        let value = get(ctx, |pilot| pilot.acceleration).map(|old| speed(ctx, value, old));
        set(ctx, |pilot| pilot.acceleration = value.unwrap_or_default());
    });
    table.add(Action::SWMG_GetLateralAccelerationPerSecond, |ctx: &mut Ctx<'_>| {
        now(ctx).map(|(ride, _)| ride.pilot.lateral_acceleration)
    });
    table.k1(Action::SWMG_SetLateralAccelerationPerSecond, |ctx: &mut Ctx<'_>, value: f32| {
        set(ctx, |pilot| pilot.lateral_acceleration = value);
    });
    // In K2 a swift character steers harder (K2 0x006f8920).
    table.k2(Action::SWMG_SetLateralAccelerationPerSecond, |ctx: &mut Ctx<'_>, value: f32| {
        let player = ctx.world.party.player;
        let modifier = by_rules(ctx.world, ctx.content, player, |player| player.modifier(Ability::Dexterity));
        let share = modifier.unwrap_or_default() as f32 * 0.3;
        set(ctx, |pilot| pilot.lateral_acceleration = value * share + value);
    });
    table.add(Action::SWMG_GetPlayerOffset, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.offset));
    table.add(Action::SWMG_SetPlayerOffset, |ctx: &mut Ctx<'_>, value: Vec3| {
        let kind = now(ctx).map(|(ride, _)| ride.kind);
        set(ctx, |pilot| pilot.offset = kind.map_or(value, |kind| pilot.held(kind, value)));
    });
    table.add(Action::SWMG_GetPlayerOrigin, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.origin));
    // Before the start the player goes there, too (K1 0x0066cfd0).
    table.add(Action::SWMG_SetPlayerOrigin, |ctx: &mut Ctx<'_>, value: Vec3| {
        let has_started = player_of(ctx).is_some_and(|player| player.has_started);
        set(ctx, |pilot| {
            pilot.origin = value;
            pilot.offset = if has_started { pilot.offset } else { value };
        });
    });
    table.add(Action::SWMG_GetPlayerTunnelPos, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.tunnel));
    table.add(Action::SWMG_SetPlayerTunnelPos, |ctx: &mut Ctx<'_>, value: Vec3| set(ctx, |pilot| pilot.tunnel = value));
    table.add(Action::SWMG_GetPlayerTunnelNeg, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.tunnel_back));
    table.add(Action::SWMG_SetPlayerTunnelNeg, |ctx: &mut Ctx<'_>, value: Vec3| {
        set(ctx, |pilot| pilot.tunnel_back = value);
    });
    table.add(Action::SWMG_GetPlayerTunnelInfinite, |ctx: &mut Ctx<'_>| get(ctx, |pilot| pilot.endless));
    table.add(Action::SWMG_SetPlayerTunnelInfinite, |ctx: &mut Ctx<'_>, value: Vec3| {
        set(ctx, |pilot| pilot.endless = value);
    });
    table.k2(Action::SWMG_SetJumpSpeed, |ctx: &mut Ctx<'_>, value: f32| set(ctx, |pilot| pilot.jump_speed = value));
    table.k2(Action::SWMG_PlayerApplyForce, |ctx: &mut Ctx<'_>, force: Vec3| set(ctx, |pilot| pilot.push(force)));
    // Whatever place the script names, it is the start of the track (K2 0x0083e820).
    table.k2(Action::SWMG_SetFollowerPosition, |ctx: &mut Ctx<'_>, _: Vec3| {
        if let Some((ride, course)) = now(ctx) {
            ride.player.rewind(course);
            ride.pilot.reset(ride.kind);
        }
    });
    table.k2(Action::SWMG_GetSwoopUpgrade, |ctx: &mut Ctx<'_>, slot: i32| {
        let part = *ctx.world.minigame.swoop.get(usize::try_from(slot).ok()?)?;
        let table = ctx.content.table("swoopupgrade")?;
        table.int(usize::try_from(part).ok()?, table.column("level"))
    });
    table.add(Action::SWMG_GetCameraNearClip, |ctx: &mut Ctx<'_>| now(ctx).map(|(ride, _)| ride.clip_range[0]));
    table.add(Action::SWMG_GetCameraFarClip, |ctx: &mut Ctx<'_>| now(ctx).map(|(ride, _)| ride.clip_range[1]));
    table.add(Action::SWMG_SetCameraClip, |ctx: &mut Ctx<'_>, near: f32, far: f32| {
        if let Some((ride, _)) = now(ctx) {
            ride.clip_range = [near.min(far), near.max(far)];
        }
    });
    table.add(Action::SWMG_SetSpeedBlurEffect, |ctx: &mut Ctx<'_>, is_on: bool, share: f32| {
        if let Some((ride, _)) = now(ctx) {
            ride.blur = is_on.then_some(share);
        }
    });
}

/// The banks of guns.
fn guns(table: &mut Table) {
    fn get<T>(ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, of: impl FnOnce(&Bank) -> T) -> Option<T> {
        let (ride, _) = now(ctx)?;
        ride.rider(id)?.banks.get(&u32::try_from(bank).ok()?).map(of)
    }
    fn set(ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, change: impl FnOnce(&mut Bank)) {
        let bank = u32::try_from(bank).ok();
        let rider = now(ctx).and_then(|(ride, _)| ride.rider_mut(id));
        rider.zip(bank).and_then(|(rider, bank)| rider.banks.get_mut(&bank)).map(change);
    }
    fn text(name: ResRef) -> Text {
        Text::from(name.as_str())
    }
    /// Whether an angle can be how far a gun turns: -1 is no limit (K1 0x00673990, 0x006739c0).
    fn is_spread(value: f32) -> bool {
        value >= 0.0 || value == -1.0
    }
    table.add(Action::SWMG_GetGunBankCount, |ctx: &mut Ctx<'_>, id: ObjectId| {
        now(ctx).and_then(|(ride, _)| ride.rider(id)).map(|rider| rider.banks.len() as i32)
    });
    table.add(Action::SWMG_GetGunBankBulletModel, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| text(bank.load.model))
    });
    table.add(Action::SWMG_SetGunBankBulletModel, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, model: Text| {
        let model = ResRef::from_bytes(model.as_bytes()).unwrap_or_default();
        set(ctx, id, bank, |bank| bank.load.model = model);
    });
    table.add(Action::SWMG_GetGunBankGunModel, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| text(bank.gun_model))
    });
    table.add(Action::SWMG_SetGunBankGunModel, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, model: Text| {
        let (model, step) = (ResRef::from_bytes(model.as_bytes()).unwrap_or_default(), ctx.world.clock.step());
        if let Some((ride, course)) = now(ctx)
            && let (Some(rider), Ok(bank)) = (ride.rider_mut(id), u32::try_from(bank))
        {
            rider.change_guns(course, bank, model, step);
        }
    });
    table.add(Action::SWMG_GetGunBankDamage, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| bank.load.damage)
    });
    table.add(Action::SWMG_SetGunBankDamage, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: i32| {
        set(ctx, id, bank, |bank| bank.load.damage = value);
    });
    table.add(Action::SWMG_GetGunBankTimeBetweenShots, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| bank.rate_of_fire)
    });
    table.add(Action::SWMG_SetGunBankTimeBetweenShots, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        if value >= 0.0
            && let Some(rider) = now(ctx).and_then(|(ride, _)| ride.rider_mut(id))
            && let Some((number, bank)) =
                u32::try_from(bank).ok().and_then(|bank| Some((bank, rider.banks.get_mut(&bank)?)))
        {
            let old = std::mem::replace(&mut bank.rate_of_fire, value);
            rider.guns.iter_mut().filter(|gun| gun.bank == number).for_each(|gun| gun.change_rate(old, value));
        }
    });
    table.add(Action::SWMG_GetGunBankLifespan, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| bank.load.lifespan)
    });
    table.add(Action::SWMG_SetGunBankLifespan, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| bank.load.lifespan = if value > 0.0 { value } else { bank.load.lifespan });
    });
    table.add(Action::SWMG_GetGunBankSpeed, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| bank.load.speed)
    });
    table.add(Action::SWMG_SetGunBankSpeed, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| bank.load.speed = if value >= 0.0 { value } else { bank.load.speed });
    });
    table.add(Action::SWMG_GetGunBankTarget, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        get(ctx, id, bank, |bank| bank.load.target)
    });
    // K1 0x00673880.
    table.add(Action::SWMG_SetGunBankTarget, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: i32| {
        set(ctx, id, bank, |bank| bank.load.target = if value & 0x1111_1110 == 0 { value } else { bank.load.target });
    });
    table.add(Action::SWMG_IsGunBankTargetting, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32| {
        let is_enemy = now(ctx).is_some_and(|(ride, _)| ride.player.id != id);
        get(ctx, id, bank, |_| is_enemy)
    });
    // The original asks for the numbers of the actions below here, so these four always answer 0 (K1 0x005cc700,
    // K2 0x006f7bb0).
    for action in [
        Action::SWMG_GetGunBankHorizontalSpread,
        Action::SWMG_GetGunBankVerticalSpread,
        Action::SWMG_GetGunBankSensingRadius,
        Action::SWMG_GetGunBankInaccuracy,
    ] {
        table.add(action, |_: &mut Ctx<'_>, _: ObjectId, _: i32| 0.0_f32);
    }
    table.add(Action::SWMG_SetGunBankHorizontalSpread, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| bank.aim.horizontal = if is_spread(value) { value } else { bank.aim.horizontal });
    });
    table.add(Action::SWMG_SetGunBankVerticalSpread, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| bank.aim.vertical = if is_spread(value) { value } else { bank.aim.vertical });
    });
    table.add(Action::SWMG_SetGunBankSensingRadius, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| {
            bank.aim.sensing_radius = if value >= 0.0 { value } else { bank.aim.sensing_radius };
        });
    });
    table.add(Action::SWMG_SetGunBankInaccuracy, |ctx: &mut Ctx<'_>, id: ObjectId, bank: i32, value: f32| {
        set(ctx, id, bank, |bank| bank.aim.inaccuracy = if value >= 0.0 { value } else { bank.aim.inaccuracy });
    });
}

/// What scripts can say about the sound of an engine, 0, and of a death, 1.
fn sounds(table: &mut Table) {
    fn tone<'a>(ctx: &'a mut Ctx<'_>, id: ObjectId, sound: i32) -> Option<&'a mut Tone> {
        let (ride, _) = now(ctx)?;
        ride.rider_mut(id)?.sounds.get_mut(usize::try_from(sound).ok()?)
    }
    table.add(Action::SWMG_GetSoundFrequency, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32| {
        tone(ctx, id, sound).map(|tone| tone.frequency)
    });
    table.add(Action::SWMG_SetSoundFrequency, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32, value: i32| {
        tone(ctx, id, sound).map(|tone| tone.frequency = value).unwrap_or_default();
    });
    table.add(Action::SWMG_GetSoundFrequencyIsRandom, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32| {
        tone(ctx, id, sound).map(|tone| tone.randomness)
    });
    table.add(Action::SWMG_SetSoundFrequencyIsRandom, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32, value: i32| {
        tone(ctx, id, sound).map(|tone| tone.randomness = value).unwrap_or_default();
    });
    table.add(Action::SWMG_GetSoundVolume, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32| {
        tone(ctx, id, sound).map(|tone| tone.volume)
    });
    table.add(Action::SWMG_SetSoundVolume, |ctx: &mut Ctx<'_>, id: ObjectId, sound: i32, value: i32| {
        tone(ctx, id, sound).map(|tone| tone.volume = value).unwrap_or_default();
    });
}

/// K1 0x005cb730. Without a name everything ends that plays.
fn play_animation(ctx: &mut Ctx<'_>, id: ObjectId, clip: Text, loops: bool, waits: bool, on_top: bool) {
    let game = ctx.content.game();
    let Some((ride, course)) = now(ctx) else { return };
    let how = How { once: !loops, queued: waits, on_top, ..How::default() };
    ride.play_on(course, game, id, &String::from_utf8_lossy(clip.as_bytes()), how);
}

/// K1 0x005cbdb0.
fn remove_animation(ctx: &mut Ctx<'_>, id: ObjectId, clip: Text) {
    let Some((ride, course)) = now(ctx) else { return };
    ride.end_on(course, id, &String::from_utf8_lossy(clip.as_bytes()));
}
