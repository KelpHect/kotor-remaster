//! Models of both games: the MDL file holds nodes, faces and animations, the MDX file the vertices.
//!
//! [`Model::read`] turns both into plain arrays. Nothing in the result refers to the files.

mod animation;
mod effect;
mod join;
#[cfg(any(test, feature = "test-util"))]
pub mod made_up;
mod mesh;
mod read;
mod sample;
#[cfg(test)]
mod tests;
mod track;

pub use animation::{Animation, AnimationNode, Clip, ClipList, Event};
pub use effect::{Blend, Emitter, EmitterFlags, EmitterUpdate, Flare, Light, ParticleShape};
pub use join::{Joined, Joints};
pub use mesh::{Dangly, Dirt, Face, FaceBox, FaceBoxContent, Mesh, MeshKind, Skin, SkinBone, TangentFrame, UvScroll};
pub use read::place_at_rest;
pub use sample::Value;
pub use track::{Keys, Property, Track, TrackSpan, Tracks};

use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use crate::{Game, ResRef};

/// A model: a tree of nodes, and the clips that move them.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The game whose format the files have.
    pub game: Game,
    /// The name inside the file, which may differ from the file's.
    pub name: Box<str>,
    /// The model whose clips this one also plays.
    pub supermodel: Option<ResRef>,
    /// How much longer this model's bones are than its supermodel's. It scales the positions in inherited clips.
    pub animation_scale: f32,
    /// What the model is for.
    pub class: ModelClass,
    /// Two flags of the file whose use depends on the class.
    pub subclass: u8,
    /// Whether the fog of an area covers the model. Skies turn it off.
    pub fog: bool,
    /// All nodes, each after its parent and before the parent's next child.
    pub nodes: Vec<Node>,
    /// Clips move only this node and those below it. It is the first node, except on heads, where it is the neck.
    pub animation_root: usize,
    /// The clips the file itself holds.
    pub animations: Vec<Animation>,
    /// The values of the nodes at rest, by [`Node::tracks`].
    pub rest: Tracks,
}

/// What a model is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
#[non_exhaustive]
pub enum ModelClass {
    /// Rooms and everything without a class of its own.
    Other,
    /// A visual effect.
    Effect,
    /// A piece of ground.
    Tile,
    /// A creature or a part of one.
    Character,
    /// A door.
    Door,
    /// A lightsaber.
    Lightsaber,
    /// A placeable object.
    Placeable,
    /// A ship of a minigame.
    Flyer,
}

/// One node of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The name, as the file spells it. Look it up without regard to case.
    pub name: Box<str>,
    /// The number clips know the node by, shared along the chain of supermodels. Negative when no clip moves it.
    pub part: i16,
    /// The parent's place in [`Model::nodes`].
    pub parent: Option<usize>,
    /// The place in the parent's space at rest.
    pub position: Vec3,
    /// The turn in the parent's space at rest.
    pub orientation: Quat,
    /// What the node is.
    pub kind: NodeKind,
    /// Its values at rest in [`Model::rest`], such as the colour of a light.
    pub tracks: TrackSpan,
}

/// What a node is.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    /// A place without anything to see: a bone or a hook.
    Dummy,
    /// Triangles.
    Mesh(Box<Mesh>),
    /// A light.
    Light(Box<Light>),
    /// A source of particles.
    Emitter(Box<Emitter>),
    /// Another model stands here.
    Reference(Reference),
    /// A camera.
    Camera,
}

/// Another model that stands at a node.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Reference {
    /// The model. Empty names stand under emitters and only mark where a bolt ends.
    pub model: Option<ResRef>,
    /// Whether the game may put another model in its place.
    pub reattachable: bool,
}

impl Model {
    /// The place of the first node with this name, without regard to case.
    pub fn find_node(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.name.eq_ignore_ascii_case(name))
    }

    /// The model's own clip with this name, without regard to case.
    pub fn find_animation(&self, name: &str) -> Option<&Animation> {
        self.animations.iter().find(|animation| animation.name.eq_ignore_ascii_case(name))
    }

    /// The values a node has at rest.
    pub fn rest_tracks(&self, node: &Node) -> impl Iterator<Item = Track<'_>> {
        self.rest.span(node.tracks)
    }
}

impl Node {
    /// The triangles of a mesh node.
    pub fn mesh(&self) -> Option<&Mesh> {
        match &self.kind {
            NodeKind::Mesh(mesh) => Some(mesh),
            _ => None,
        }
    }
}
