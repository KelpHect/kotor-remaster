//! The water of both games: seas, lakes, pools, streams and falls.
//!
//! [`survey`] finds the water of an area in the files of the game. Its result, [`AreaWater`], is content that people and
//! agents can refine in `content/water/<area>.json`.

mod content;
mod ground;
mod scenery;
mod survey;

pub use content::{AreaWater, Below, Body, Fall, Kind, Liquid, Liquids, MeshName, Shore, Swell, Wind};
pub use ground::{Cell, Ground};
pub use scenery::{GroundFace, Part, Place, Scenery, SceneryError};
pub use survey::survey;
