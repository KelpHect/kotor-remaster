use ke_formats::model::Property;
use ke_math::real::{asin, atan2};
use ke_math::{Affine3, Quat, Vec3};

use crate::play::STEPS_PER_SECOND;
use crate::pose::Pose;
use crate::sample::Value;

/// A head that follows something, on top of everything that plays (K1 0x00487190, 0x00481dc0; K2 0x004dca80, 0x004dbac0).
///
/// Its goal moves, so unlike a clip it can't be worked out from the step in which it started. The game keeps it and moves
/// it on once in every step, with [`follow`](Self::follow) or [`let_go`](Self::let_go). The original lets go when the
/// target stands more than 10 m away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub(crate) node: usize,
    /// How the node is turned in the space of its parent.
    pub(crate) turn: Quat,
    /// The share it has in the turn of the node. The rest is that of the clips.
    pub(crate) weight: f32,
    /// How far it goes to each side, and up and down, in radians.
    arcs: [f32; 2],
}

/// The original goes the way to the goal in a quarter of a second, but sets out anew in every frame. This is the part of
/// the way that a step makes.
const PER_STEP: f32 = 4.0 / STEPS_PER_SECOND as f32;

impl Look {
    /// Begins a look with a node as it is turned in a pose: `hturn_g` for heads. `sideways` and `upwards` are the
    /// largest angles in radians, the `head_arc_h` and `head_arc_v` of a creature. Neither gets larger than 89 degrees.
    ///
    /// # Panics
    ///
    /// Panics when the model has no such node.
    pub fn new(pose: &Pose<'_>, node: usize, sideways: f32, upwards: f32) -> Self {
        let largest = 89_f32.to_radians();
        Self { node, turn: pose.turn(node), weight: 1.0, arcs: [sideways, upwards].map(|arc| arc.abs().min(largest)) }
    }

    /// Goes on towards a target for a step. `place` is the node's in the pose of the last step, this look included, and
    /// `target` a point in the same space, in which the creature stands upright.
    pub fn follow(&mut self, place: &Affine3, target: Vec3) {
        let level = |direction: Vec3| Vec3::new(direction.x, direction.y, 0.0).try_normalize();
        let way = target - place.translation;
        let round = match (level(place.matrix3.y_axis), level(way)) {
            (Some(ahead), Some(to)) => Quat::from_rotation_arc(ahead, to),
            _ => Quat::IDENTITY,
        };
        let ahead = round * (self.turn * Vec3::Y);
        let sideways = atan2(f64::from(-ahead.x), ahead.y.into()) as f32;
        let upwards = asin(way.normalize_or_zero().z.clamp(-1.0, 1.0).into()) as f32;
        let goal = Quat::from_rotation_z(sideways.clamp(-self.arcs[0], self.arcs[0]))
            * Quat::from_rotation_x(upwards.clamp(-self.arcs[1], self.arcs[1]));
        self.turn = self.turn.blend(goal, PER_STEP);
        self.weight = 1.0;
    }

    /// Gives the node back to the clips for a step. That takes a quarter of a second. Says whether something of the look is
    /// left.
    pub fn let_go(&mut self) -> bool {
        self.weight = (self.weight - PER_STEP).max(0.0);
        // What is left after the last step is rounding.
        self.weight > PER_STEP * 0.5
    }

    /// The look between this step and the `next` one, for a moment to draw.
    pub fn between(&self, next: &Self, fraction: f32) -> Self {
        Self { turn: self.turn.blend(next.turn, fraction), weight: self.weight.blend(next.weight, fraction), ..*next }
    }
}

impl<'a> Pose<'a> {
    /// The same pose with a head that follows something.
    #[must_use]
    pub fn with_look(mut self, look: Look) -> Self {
        self.look = Some(look);
        self
    }

    /// The turn of a node in the space of its parent.
    pub(crate) fn turn(&self, node: usize) -> Quat {
        let turn = self.value(node, Property::ORIENTATION, self.skeleton.bones[node].orientation);
        match &self.look {
            Some(look) if look.node == node => turn.blend(look.turn, look.weight),
            _ => turn,
        }
    }
}
