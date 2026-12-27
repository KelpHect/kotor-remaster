//! Draws the world and the interface.
//!
//! A [`Renderer`] keeps everything that is drawn in tables on the graphics card, the GPU scene, and changes in them only what
//! changed in the snapshots of the game. Every frame is a list of passes for [`ke_graph`].
//!
//! | Folder | What it holds |
//! |---|---|
//! | `scene` | the GPU scene: models, textures, materials, parts, lights, areas, cameras |
//! | `classic` | the passes of the Classic frame, which looks like the original |
//! | `remaster` | the passes of the Remaster frame, which works with light |
//! | `shadows` | the volumes of darkness behind characters and things, for both looks |
//! | `sky` | the Remaster's sky: air, suns, moons and stars, and the light that they throw on the ground |
//! | `surfaces` | what the surfaces of the games are made of, for the Remaster |
//! | `interface` | the passes that draw the screens and movies, for both looks |
//! | `effects` | what moves on its own: particles, bolts and the wind |
//! | `video` | what changes the whole picture in the end, for both looks: the view of a camera, and blur |
//! | `water` | the Remaster's water: finding it in the files, waves, surfaces, shores, falls, the view from below |
//!
//! # How a pass is made
//!
//! A pass is a small struct that holds its pipelines, in a file of its own with its HLSL beside it. Its function `add` puts it
//! into the frame. A pass that draws into the picture gets a `Canvas`: the targets, the camera and the tables of the scene.
//!
//! `classic/surface.ms.hlsl` is compiled with the crate and becomes `shaders::classic::SURFACE_MS`. Shaders include files by
//! their place in `src`: `scene/scene.hlsli` has the tables and what every pass finds in `b1`, `scene/view.hlsli` has the
//! camera in `b2`. The structs in there have the same members as those in Rust, which `shader_data!` lays out for constants
//! and `rows!` for tables.

#![forbid(unsafe_code)]

mod classic;
pub mod effects;
mod error;
mod gamma;
mod interface;
mod remaster;
mod renderer;
mod rows;
mod scene;
mod shadows;
mod shot;
pub mod sky;
pub mod surfaces;
mod video;
pub mod water;

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

pub use error::RenderError;
pub use remaster::{Antialiasing, AreaLight, DrawingSize, RemasterSettings, Sun};
pub use renderer::{Look, Renderer};
pub use shot::Shot;
