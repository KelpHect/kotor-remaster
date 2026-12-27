//! The remaster's own content: things, lamps and plants that the original never had, and what of it they cover.
//!
//! [`AreaScene`] is what a file in `content/scenes` holds, one for each area. [`Stage`] works out from it what stands
//! where at an hour of the day.
//!
//! It is for the eye alone. Nothing here changes the game: people walk on the original's ground, through its doors.

#![forbid(unsafe_code)]

mod file;
mod mesh_name;
mod stage;

pub use file::{AreaScene, Beam, Cover, Covered, Hours, PlacedLamp, PlacedThing, Scatter, SceneError};
pub use mesh_name::MeshName;
pub use stage::{Lamp, LampBeam, Stage, StageCover, StageThing};
