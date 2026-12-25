use ke_formats::ResRef;
use ke_formats::model::FaceBox;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

/// What rays, clicks and shots hit of a model, and the ground that grass grows on: all triangles but those of skins, drawn or
/// not (K1 0x0046b4c0, 0x004429d0).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Shape {
    /// One for every mesh of the file, in the order of its nodes.
    pub parts: Vec<ShapePart>,
}

/// The triangles of one mesh.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct ShapePart {
    /// The node, by its place in [`Model::nodes`](crate::Model::nodes). It moves them.
    pub node: u32,
    /// Whether they are drawn too. A creature with a skin has simple meshes on its bones that only exist to be hit.
    pub is_drawn: bool,
    /// The vertices in the space of the node, as the file has them.
    pub positions: Vec<Vec3>,
    /// Three vertices each, counter-clockwise when seen from the front.
    pub triangles: Vec<[u16; 3]>,
    /// The ground of a room. The original never draws it (K1 0x00471560).
    pub ground: Option<Box<Ground>>,
}

/// What a mesh to walk on has besides its triangles.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Ground {
    /// For every triangle the row of `surfacemat.2da`.
    pub surfaces: Vec<u32>,
    /// The triangles as a tree of boxes. The first contains all others.
    pub boxes: Vec<FaceBox>,
    /// The light that falls on the grass.
    pub lightmap: Option<ResRef>,
    /// The places of the vertices on the lightmap, or nothing.
    pub lightmap_coordinates: Vec<Vec2>,
}
