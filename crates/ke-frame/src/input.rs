use ke_math::Vec2;
use ke_reflect::Reflect;

use crate::Command;

/// Everything a step takes from outside: what the player holds down, and the commands given since the last step.
///
/// A recording of a session is its start and the inputs of its steps.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct StepInput {
    /// Where the player steers, seen from the camera: x to the right, y ahead, at most 1 long.
    pub movement: Vec2,
    /// Which way the camera looks, in radians against the clock from +X. The camera turns at the frame rate, outside
    /// the game.
    pub heading: f32,
    /// What screens, console, tools and test routes asked for, in that order.
    pub commands: Vec<Command>,
}
