use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::{ObjectId, Place};

/// A button of a race or a turret. It counts when it goes down: holding it does nothing more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum MinigameButton {
    /// Fires the guns. In a race it shifts the gears.
    Fire,
    /// The other button. In a race of K2 the swoop jumps, else it fires the guns, too.
    Jump,
    /// K2: gives the race up while it is paused, and lets the time go on.
    GiveUp,
}

/// A race or a fight at a turret.
///
/// Speed, gears and time are shown by the models themselves, as in the original. This is for those who want to know more,
/// such as routes that play by themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct MinigameView {
    /// What it is.
    pub kind: MinigameKind,
    /// The player.
    pub player: MinigameRider,
    /// How far the player is beside the track, in metres. At a turret these are the angles by which it is turned, in
    /// degrees: about X up and down, about Z to the sides.
    pub offset: Vec3,
    /// The least and the most that this can be.
    pub limits: [Vec3; 2],
    /// The speed of the player. At 100 the track goes by as it was made.
    pub speed: f32,
    /// Everybody else on a track, in the order in which scripts count them.
    pub others: Vec<MinigameRider>,
    /// What stands in the way, as far as one can run into it.
    pub obstacles: Vec<MinigameObstacle>,
    /// The player's guns.
    pub guns: Vec<MinigameGun>,
}

/// What kind of game it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinigameKind {
    /// A swoop race.
    Race,
    /// A turret.
    Turret,
}

/// Somebody or something on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinigameRider {
    /// Its number.
    pub object: ObjectId,
    /// Where it is.
    pub place: Place,
    /// Where it goes, in metres per second.
    pub velocity: Vec3,
    /// The size of the ball that others run into.
    pub radius: f32,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is whole.
    pub max_hit_points: i32,
    /// Whether one rides through it and something happens, as with the pads that make a swoop faster. All others are better
    /// left alone.
    pub is_trigger: bool,
}

/// Something that stands in the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinigameObstacle {
    /// Its number.
    pub object: ObjectId,
    /// The corner of the box around it with the smallest coordinates.
    pub min: Vec3,
    /// The corner with the largest coordinates.
    pub max: Vec3,
}

/// A gun of the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinigameGun {
    /// Where bullets leave it, and how it is turned: they fly along its Y axis.
    pub place: Place,
    /// How fast they fly, in metres per second.
    pub bullet_speed: f32,
    /// The seconds until it can fire again.
    pub cooldown: f32,
}
