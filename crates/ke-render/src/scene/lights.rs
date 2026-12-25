use ke_math::{Vec3, Vec4};

use crate::rows::rows;

rows! {
    /// The light on one object: `Lights` in `scene.hlsli`.
    pub(crate) struct LightsRow {
        /// The light from everywhere.
        ambient: Vec3,
        /// How many of the others there are.
        count: u32,
        /// For each light where it is and how it fades with the square of the distance, then its colour.
        lights: [Vec4; 6],
    }
}

impl LightsRow {
    /// Only the same light everywhere.
    pub(crate) fn ambient(ambient: Vec3) -> Self {
        Self { ambient, count: 0, lights: [Vec4::ZERO; 6] }
    }
}
