//! Guns and what they shoot.

use ke_formats::ResRef;
use ke_formats::area::GunBank;
use ke_frame::ObjectId;
use ke_math::real::atan2;
use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use super::body::{Body, along};
use super::clips::STEP;
use super::rider::Shot;
use crate::random::Random;

/// Guns that are alike and fire together.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameGunBank")]
pub struct Bank {
    /// The model of its guns.
    pub gun_model: ResRef,
    /// The sound of a shot.
    pub fire_sound: ResRef,
    /// What it shoots.
    pub load: Load,
    /// The seconds between two shots.
    pub rate_of_fire: f32,
    /// How enemies aim with it.
    pub aim: Aim,
}

/// What a gun shoots.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameLoad")]
pub struct Load {
    /// The model of a bullet.
    pub model: ResRef,
    /// The sound of a hit.
    pub hit_sound: ResRef,
    /// The hit points that it takes.
    pub damage: i32,
    /// Whom it hurts: 1 the player, 2 enemies.
    pub target: i32,
    /// Metres per second.
    pub speed: f32,
    /// The seconds after which it is gone.
    pub lifespan: f32,
}

/// How an enemy aims.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MinigameAim")]
pub struct Aim {
    /// How far it sees, in metres.
    pub sensing_radius: f32,
    /// How far its guns turn to each side, in degrees.
    pub horizontal: f32,
    /// How far they turn up and down.
    pub vertical: f32,
    /// How far beside the target a shot goes: a share of the target's size.
    pub inaccuracy: f32,
}

/// A gun on a model.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameGun")]
pub struct Gun {
    /// The number of its bank.
    pub bank: u32,
    /// The gun itself.
    pub body: Body,
    /// The number of the model that it is on.
    pub holder: ObjectId,
    /// The place of its node in that model.
    pub node: u32,
    /// The seconds until it can fire again.
    pub cooldown: f32,
}

/// A bullet on its way.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameBullet")]
pub struct Bullet {
    /// Its model. It flies along its Y axis.
    pub body: Body,
    /// What it is.
    pub load: Load,
    /// The seconds that it has left.
    pub life: f32,
    /// Who shot it. It passes through whoever that is.
    pub shooter: ObjectId,
}

impl Bank {
    /// The bank as the file has it. Values that make no sense count as none (K1 0x00673840, 0x00673860, 0x00673970).
    pub(super) fn new(from: &GunBank) -> Option<Self> {
        let bullet = from.bullet.as_ref()?;
        Some(Self {
            gun_model: from.model,
            fire_sound: from.fire_sound,
            load: Load {
                model: bullet.model,
                hit_sound: bullet.collision_sound,
                damage: bullet.damage as i32,
                target: bullet.target_type as i32,
                speed: bullet.speed.max(0.0),
                lifespan: bullet.lifespan.max(0.0),
            },
            rate_of_fire: bullet.rate_of_fire.max(0.0),
            aim: Aim {
                sensing_radius: from.sensing_radius.max(0.0),
                horizontal: from.horizontal_spread,
                vertical: from.vertical_spread,
                inaccuracy: from.inaccuracy.max(0.0),
            },
        })
    }
}

impl Load {
    /// What scripts can know about it.
    pub(super) fn shot(&self) -> Shot {
        Shot { damage: self.damage, target: self.target, sound: self.hit_sound }
    }
}

impl Gun {
    /// A gun of a bank on a node of a model. It can fire at once.
    pub(super) fn new(bank: u32, body: Body, holder: ObjectId, node: usize) -> Self {
        Self { bank, body, holder, node: node as u32, cooldown: 0.0 }
    }

    /// Lets it cool down for a step.
    pub(super) fn cool(&mut self) {
        self.cooldown = (self.cooldown - STEP).max(0.0);
    }

    /// Changes how fast it fires, from `old` seconds between two shots to `new` ones.
    pub(super) fn change_rate(&mut self, old: f32, new: f32) {
        self.cooldown = wait(self.cooldown, old, new);
    }
}

/// How long a gun still has to wait when its shots come faster or slower from now on (K1 0x006daf60).
fn wait(cooldown: f32, old: f32, new: f32) -> f32 {
    if cooldown > 0.0 && cooldown < old { (cooldown - (old - new)).max(0.0) } else { cooldown }
}

impl Bullet {
    /// Flies on for a step. Whether it still exists (K1 0x006db090).
    pub(super) fn fly(&mut self) -> bool {
        self.life -= STEP;
        let ahead = self.body.turn * Vec3::Y;
        self.body.go((self.body.position + ahead * (self.load.speed * STEP), self.body.turn));
        self.life > 0.0
    }
}

/// What an enemy shoots at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Target {
    pub position: Vec3,
    pub turn: Quat,
    /// The point that is aimed at, from the target's own.
    pub offset: Vec3,
    /// How large it is.
    pub radius: f32,
}

/// Turns a gun towards a target, as far as it goes, and says whether it can hit. Nothing when the target is too far away
/// (K1 0x006db180). `turn` is that of the gun when it looks straight ahead.
pub(super) fn aim(at: Vec3, turn: Quat, aim: &Aim, target: &Target) -> Option<(Quat, bool)> {
    let back = turn.inverse();
    let line = back * (target.position - (at + back * target.offset));
    if line.length_squared() > aim.sensing_radius * aim.sensing_radius {
        return None;
    }
    let degrees = |y: f32, x: f32| atan2(y.into(), x.into()).to_degrees() as f32;
    let (yaw, pitch) = (degrees(-line.x, line.y), degrees(line.z, line.truncate().length()));
    // A spread of -1 is no limit to the scripts, but nothing is ever within it.
    let within = |angle: f32, spread: f32| if angle.abs() > spread { spread.copysign(angle) } else { angle };
    let (held_yaw, held_pitch) = (within(yaw, aim.horizontal), within(pitch, aim.vertical));
    let turned = turn * Quat::from_rotation_z(held_yaw.to_radians()) * Quat::from_rotation_x(held_pitch.to_radians());
    Some((turned, (held_yaw, held_pitch) == (yaw, pitch)))
}

/// The turn of an enemy's bullet that leaves the gun at `from` (K1 0x00673a40, K2 0x0083eb30). It goes a bit beside the
/// target, by a share of the target's size.
pub(super) fn shoot_at(from: Vec3, aim: &Aim, target: &Target, draw_order: [usize; 3], random: &mut Random) -> Quat {
    let mut point = target.position + target.turn.inverse() * target.offset;
    if aim.inaccuracy > 0.0 {
        let mut scatter = [0.0; 3];
        for axis in draw_order {
            scatter[axis] = (random.draw() - 0x3fff) as f32;
        }
        let scatter = Vec3::from_array(scatter).normalize_or_zero() * (target.radius * aim.inaccuracy);
        let line = (point - from).normalize_or_zero();
        point += scatter - line * line.dot(scatter);
    }
    along(point - from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIM: Aim = Aim { sensing_radius: 100.0, horizontal: 30.0, vertical: 20.0, inaccuracy: 0.5 };

    fn target(position: Vec3) -> Target {
        Target { position, turn: Quat::IDENTITY, offset: Vec3::ZERO, radius: 4.0 }
    }

    #[test]
    fn a_gun_turns_to_its_target() {
        let turned = |line: Vec3| aim(Vec3::ZERO, Quat::IDENTITY, &AIM, &target(line)).expect("it is near enough");
        let line = Vec3::new(3.0, 20.0, 2.0);
        let (turn, on_target) = turned(line);
        assert!(on_target && (turn * Vec3::Y).distance(line.normalize()) < 1e-5);
        let (turn, on_target) = turned(Vec3::new(30.0, 0.0, 0.0));
        let edge = Quat::from_rotation_z(-30_f32.to_radians()) * Vec3::Y;
        assert!(!on_target && (turn * Vec3::Y).distance(edge) < 1e-5, "it turns as far as it can");
        assert!(!turned(Vec3::new(0.0, 5.0, 40.0)).1);
        assert_eq!(aim(Vec3::ZERO, Quat::IDENTITY, &AIM, &target(Vec3::Y * 101.0)), None);
    }

    #[test]
    fn a_gun_on_a_tilted_ship_aims_from_there() {
        let turn = Quat::from_rotation_z(1.0) * Quat::from_rotation_x(0.4);
        let line = turn * Vec3::new(-2.0, 9.0, 1.0);
        let (turned, on_target) = aim(Vec3::X, turn, &AIM, &target(Vec3::X + line)).expect("near enough");
        assert!(on_target && (turned * Vec3::Y).distance(line.normalize()) < 1e-5);
    }

    #[test]
    fn a_shot_goes_beside_the_target_by_a_share_of_its_size() {
        let mut random = Random::new(3);
        let at = Vec3::new(0.0, 50.0, 0.0);
        for _ in 0..100 {
            let line = shoot_at(Vec3::ZERO, &AIM, &target(at), [2, 1, 0], &mut random) * Vec3::Y;
            let passes = line * (50.0 / line.y);
            assert!(passes.distance(at) <= 2.0 + 1e-3, "{passes:?}");
        }
        let exact = Aim { inaccuracy: 0.0, ..AIM };
        assert!((shoot_at(Vec3::ZERO, &exact, &target(at), [2, 1, 0], &mut random) * Vec3::Y).distance(Vec3::Y) < 1e-6);
    }

    #[test]
    fn a_change_of_the_rate_changes_the_wait() {
        assert!((wait(0.3, 0.5, 0.4) - 0.2).abs() < 1e-6);
        assert_eq!(wait(0.2, 0.4, 0.1), 0.0);
        assert!((wait(0.2, 0.4, 0.6) - 0.4).abs() < 1e-6);
        assert_eq!(wait(0.0, 0.1, 5.0), 0.0, "it can fire already");
        assert_eq!(wait(0.5, 0.5, 0.1), 0.5, "right after a shot nothing changes");
    }
}
