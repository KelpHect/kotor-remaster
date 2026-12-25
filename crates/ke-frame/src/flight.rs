use ke_formats::ResRef;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::ObjectId;

/// Something that flies from somebody to somebody else or to a place: a bolt, a grenade, a lightsaber.
///
/// Where its way starts and ends on the bodies is up to the picture. The game knows without it when somebody is hurt.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Flight {
    /// Its number. No other flight ever has the same.
    pub id: u32,
    /// What it looks like. The nose of the model is ahead.
    pub model: ResRef,
    /// The clip that it plays over and over, if its model has it.
    pub clip: ResRef,
    /// Whose it is.
    pub from: ObjectId,
    /// Where on that body it starts. The place is taken when it starts, and doesn't follow the body.
    pub start: FlightStart,
    /// A model that flashes at that place when it starts, with its clip `impact`. It moves with the weapon.
    pub flash: Option<ResRef>,
    /// The parts of its way, one after the other.
    pub legs: Vec<Leg>,
    /// The step in which it started.
    pub since: u64,
}

/// Where something starts to fly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum FlightStart {
    /// At the weapon in the right or the left hand. Creatures with a built-in weapon have the node `rbullet` or `lbullet`
    /// for it, and the models of all others `bullethook` (K1 0x006501b0). Without either it is 1.5 m above the feet.
    Weapon {
        /// Whether it is the left hand.
        is_left: bool,
    },
    /// At this node of the body, or at its feet when there is none.
    Node(ResRef),
}

/// A part of the way of something that flies.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Leg {
    /// Where it leads.
    pub to: FlightEnd,
    /// How long it takes, in milliseconds.
    pub millis: u32,
    /// How fast it starts, in metres per second, when it doesn't go straight. It always accelerates by the same amount then,
    /// such that it arrives in time.
    pub push: Option<Vec3>,
    /// So far before its end it goes over to the next part already, in metres. That one takes over the time that is left.
    pub stops_before: f32,
}

/// Where a part of a way leads.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub enum FlightEnd {
    /// To this node of somebody, wherever he goes meanwhile. Things put their own name and `_` before that of the node.
    /// Without such a node it is 1.25 m above the feet (K1 0x006d7590).
    Body(ObjectId, ResRef),
    /// To a place.
    Place(Vec3),
}
