//! Finds, converts, loads, shares, reloads and frees all content.
//!
//! Content comes in layers, each over the one before: the player's install, mods, remaster content and settings.

#![forbid(unsafe_code)]

mod asset;
mod assets;
mod clips;
mod convert;
mod layers;
mod model;
mod shape;
mod stand_in;
mod texture;

pub use asset::{AnyHandle, Asset, AssetKind, Handle};
pub use assets::{Assets, Hold, Origin, Priority, Problem, State, Usage};
pub use clips::{Clip, ClipNode, Clips};
pub use layers::{Found, Layer, Layers};
pub use model::{
    BladeTrail, Bone, Bounds, Caster, CasterFace, DetailLevel, Geometry, Material, Mesh, MeshKind, Meshlet, Model,
    Node, NodeKind,
};
pub use shape::{Ground, Shape, ShapePart};
pub use texture::{Arrangement, Level, Texture, TextureFormat};
