use ke_frame::{Camera, DrawList, Snapshot};

/// What a frame shows: a moment between two steps of the game, and who looks at it.
#[derive(Clone, Copy, Debug)]
pub struct Shot<'a> {
    /// The world after the last step before the moment.
    pub before: &'a Snapshot,
    /// The world after the next step. The same as `before` when time stands still.
    pub after: &'a Snapshot,
    /// How far the moment is on the way from one to the other, from 0 to 1.
    pub fraction: f32,
    /// Where the player looks from. A camera in the snapshots goes first.
    pub camera: Camera,
    /// What the interface puts over the picture.
    pub interface: &'a DrawList,
    /// The seconds that effects have been running. They follow the game's speed, but not its steps.
    pub seconds: f32,
}

impl Shot<'_> {
    /// The camera of the moment: that of the game when it asks for one, or else that of the player.
    pub(crate) fn moment_camera(&self) -> Camera {
        match (self.before.camera, self.after.camera) {
            (Some(before), Some(after)) if is_same_shot(&before, &after) => Camera {
                eye: before.eye.lerp(after.eye, self.fraction),
                forward: before.forward.lerp(after.forward, self.fraction).normalize(),
                up: before.up.lerp(after.up, self.fraction).normalize(),
                field_of_view: before.field_of_view + (after.field_of_view - before.field_of_view) * self.fraction,
            },
            (_, Some(after)) => after,
            (_, None) => self.camera,
        }
    }
}

/// Whether a camera moved from one place to the other, and didn't cut to another view.
fn is_same_shot(before: &Camera, after: &Camera) -> bool {
    /// The farthest a camera moves in a step, in metres. That is 120 metres in a second.
    const FARTHEST: f32 = 2.0;
    /// The cosine of the most it turns in a step: 10 degrees.
    const LEAST: f32 = 0.985;
    before.eye.distance(after.eye) < FARTHEST
        && before.forward.dot(after.forward) > LEAST
        && before.up.dot(after.up) > LEAST
}
