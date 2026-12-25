//! Finds, converts, loads, shares, reloads and frees all content.
//!
//! Content comes in layers, each over the one before: the player's install, mods, remaster content and settings.
//! [`Layers`] searches them. [`Assets`] loads what is found there by name, on background threads, and stores what it
//! converted for the next start.
//!
//! A model comes in three parts, because they have different users: the [`Model`] is what is drawn, the [`Rig`] what moves
//! and shines, the [`Shape`] what is hit.

#![forbid(unsafe_code)]

mod asset;
mod assets;
mod convert;
mod layers;
mod load;
mod model;
mod rig;
mod shape;
mod shelf;
mod stand_in;
mod store;
mod texture;

pub use asset::{AnyHandle, Asset, AssetKind, Handle};
pub use assets::{Assets, Hold, Options, Origin, Priority, Problem, State, Usage};
pub use layers::{Found, Layer, Layers};
pub use model::{
    BladeTrail, Bone, Bounds, Caster, CasterFace, DetailLevel, Geometry, Material, Mesh, MeshKind, Meshlet, Model,
};
pub use rig::Rig;
pub use shape::{Ground, Shape, ShapePart};
pub use texture::{Arrangement, Level, Texture, TextureFormat};
