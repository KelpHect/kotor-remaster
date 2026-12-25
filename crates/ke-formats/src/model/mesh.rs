use ke_math::{Quat, Vec2, Vec3};
use ke_reflect::Reflect;

use crate::ResRef;

/// Triangles with one material.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// What holds the vertices in place.
    pub kind: MeshKind,
    /// The vertices, in the space of the node.
    pub positions: Vec<Vec3>,
    /// One for every vertex. A few shipped ones have no length.
    pub normals: Vec<Vec3>,
    /// The places on the texture, one for every vertex, or empty.
    pub texture_coordinates: Vec<Vec2>,
    /// The places on the lightmap, one for every vertex, or empty.
    pub lightmap_coordinates: Vec<Vec2>,
    /// The directions a bump map refers to, one for every vertex, or empty.
    pub tangents: Vec<TangentFrame>,
    /// Three vertices each, counter-clockwise when seen from the front. All of them exist.
    pub triangles: Vec<[u16; 3]>,
    /// What else the file knows of each triangle. Empty for a lightsaber's blade.
    pub faces: Vec<Face>,
    /// The smallest coordinates, as the file states them: usually those of the vertices and the origin.
    pub min: Vec3,
    /// The largest coordinates, in the same way.
    pub max: Vec3,
    /// The texture.
    pub texture: Option<ResRef>,
    /// The light that was computed when the game was made.
    pub lightmap: Option<ResRef>,
    /// The colour under lamps.
    pub diffuse: Vec3,
    /// The colour under ambient light.
    pub ambient: Vec3,
    /// Where the mesh stands in the order in which transparent ones are drawn. 0 draws it with the solid ones.
    pub transparency_hint: u32,
    /// How the texture moves over the mesh.
    pub scroll: Option<UvScroll>,
    /// Whether it is drawn at all. Clicks and shots hit it anyway.
    pub render: bool,
    /// Whether it casts a shadow.
    pub shadow: bool,
    /// Whether light beams through it.
    pub beaming: bool,
    /// Whether the texture turns with the camera.
    pub rotate_texture: bool,
    /// Whether it belongs to the background, which K2 draws first.
    pub background: bool,
    /// The layer of dirt of K2.
    pub dirt: Option<Dirt>,
    /// Whether K2 leaves it out when the model is shown as a hologram.
    pub hidden_in_holograms: bool,
}

/// What holds the vertices of a mesh in place.
#[derive(Clone, Debug, PartialEq)]
pub enum MeshKind {
    /// The node.
    Rigid,
    /// Bones.
    Skin(Skin),
    /// Springs, which let cloth and hair swing.
    Dangly(Dangly),
    /// The node. Things collide with it and grass grows on it; it isn't drawn.
    ///
    /// The boxes form a tree with the first one at the top.
    Walkmesh(Vec<FaceBox>),
    /// The node. The blade of a lightsaber, whose 176 vertices are the two crossed planes and the rows of its trail.
    ///
    /// The triangles are those of the blade at rest (K1 0x00471860). The file's own list of faces is a placeholder.
    LightsaberBlade,
}

/// The directions a bump map refers to at one vertex.
///
/// The original's compiler made them (K1 0x0043a820). `along_v` follows the texture's V, or goes against it where the
/// texture is mirrored; `against_u` goes against its U; the first times the second points along the normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TangentFrame {
    /// The first direction.
    pub along_v: Vec3,
    /// The second direction.
    pub against_u: Vec3,
    /// The normal.
    pub normal: Vec3,
}

/// What a file knows of a triangle besides its vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Where the triangle faces.
    pub normal: Vec3,
    /// The distance of its plane from the origin, against the normal.
    pub distance: f32,
    /// The row of `surfacemat.2da` for the ground.
    pub surface: u32,
    /// The triangle behind each edge, starting with the edge from the first to the second vertex.
    pub neighbours: [Option<u16>; 3],
}

/// How a texture moves over a mesh.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct UvScroll {
    /// How far it moves.
    pub direction: Vec2,
    /// How far it trembles.
    pub jitter: f32,
    /// How quickly it trembles.
    pub jitter_speed: f32,
}

/// The layer of dirt that K2 can put over a mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Dirt {
    /// Which of the three dirt textures.
    pub texture: u16,
    /// Which coordinates place it.
    pub coordinates: u16,
}

/// Which bones pull at each vertex.
///
/// A vertex goes to the sum, over its joints, of `weight * place_of_bone * (rotation * position + translation)`. One
/// whose weights are all 0 stays with the mesh's own node.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// Four places in [`bones`](Self::bones) for every vertex. Those without a bone are 0 and have a weight of 0.
    pub joints: Vec<[u8; 4]>,
    /// How strongly each joint pulls. The sum is 1, except for a few shipped vertices.
    pub weights: Vec<[f32; 4]>,
    /// The bones.
    pub bones: Vec<SkinBone>,
}

/// A bone of a skin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinBone {
    /// The node, by its place in the model.
    pub node: usize,
    /// Takes a vertex from the space of the mesh to the space of the bone, both at rest.
    pub rotation: Quat,
    /// Moves it there after the turn.
    pub translation: Vec3,
}

/// How far the vertices of a mesh may swing.
#[derive(Clone, Debug, PartialEq)]
pub struct Dangly {
    /// For every vertex: 0 fixes it, 255 holds it by its spring alone.
    pub constraints: Vec<f32>,
    /// How far a loose vertex may go.
    pub displacement: f32,
    /// How hard the springs pull.
    pub tightness: f32,
    /// How quickly the swinging dies down.
    pub period: f32,
}

/// A box around some triangles of a walkmesh.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct FaceBox {
    /// The smallest coordinates.
    pub min: Vec3,
    /// The largest coordinates.
    pub max: Vec3,
    /// What is in it.
    pub content: FaceBoxContent,
}

/// What a box of a walkmesh holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum FaceBoxContent {
    /// One triangle, by its place in the mesh.
    Triangle(u32),
    /// Two smaller boxes, by their place in the tree.
    Boxes([u32; 2]),
}
