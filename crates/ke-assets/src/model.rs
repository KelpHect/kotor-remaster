use ke_formats::ResRef;
use ke_formats::model::{Dirt, UvScroll};
use ke_math::{Quat, Vec2, Vec3};
use ke_reflect::Reflect;

/// What is drawn of a model: its triangles, cut into meshlets, and their materials. The [`Rig`](crate::Rig) says where the
/// nodes are that they hang on.
///
/// The vertices, meshlets and triangles are the asset's [data](crate::Assets::take_data), which goes to the graphics card in
/// one piece. [`Geometry`] says where the parts of a mesh lie in it. All of it is in little-endian order and at multiples of
/// 4 bytes, as a `ByteAddressBuffer` reads it:
///
/// | Part | Bytes each | Content |
/// |---|---|---|
/// | positions | 12 | `float3`, the exact numbers of the file |
/// | surfaces | 12 | normal, then `float2`, the texture coordinates of the file |
/// | lightmap coordinates | 8 | `float2`, those of the file |
/// | tangents | 12 | along V, against U, normal, for bump maps |
/// | pulls | 12 | four weights of 16 bits, then four joints of 8 bits |
/// | constraints | 4 | `float`, how far a vertex of cloth may swing |
/// | meshlets | 32 | see [`Meshlet`] |
/// | triangles | 4 | three vertices of the meshlet, 8 bits each, the first one lowest |
///
/// Directions take 32 bits: an octahedron folded onto a square, X and Y with 16 bits each from -32767 to 32767. The files
/// also have normals without a length, which light nothing; [`Meshlet::NO_DIRECTION`] stands for them.
///
/// Positions and coordinates aren't packed. In 16 bits the seams between the meshes of a room would open by up to a
/// millimetre, and textures that repeat many times would swim. It costs 1 to 4 MB in a module.
///
/// Triangles stay in the order of the file, because surfaces that let light through look different in another order. So
/// meshlets have to be drawn in their order, too. A vertex that two meshlets use is there twice.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Model {
    /// The meshes, in the order of their nodes.
    pub meshes: Vec<Mesh>,
    /// What casts a shadow in the original's way. Only creatures and placeables have it.
    pub casters: Vec<Caster>,
    /// A box around all meshes when nothing moves, in the space of the model.
    pub bounds: Bounds,
}

/// Triangles with one material.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Mesh {
    /// The node, by its place in [`Rig::model`](crate::Rig::model).
    pub node: u32,
    /// What holds the vertices in place.
    pub kind: MeshKind,
    /// How it looks.
    pub material: Material,
    /// A box around the vertices at rest, in the space of the node.
    pub bounds: Bounds,
    /// Where its parts lie in the data.
    pub geometry: Geometry,
    /// The levels of detail, the finest first. The models of the games have one.
    pub levels: Vec<DetailLevel>,
}

/// What holds the vertices of a mesh in place.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum MeshKind {
    /// The node.
    Rigid,
    /// Bones.
    ///
    /// A vertex goes to the sum, over its joints, of `weight * place_of_bone * (rotation * position + translation)`. One
    /// whose weights are all 0 stays with the mesh's own node.
    Skin(Vec<Bone>),
    /// Springs, which let cloth and hair swing.
    Dangly {
        /// How far a loose vertex may go.
        displacement: f32,
        /// How hard the springs pull.
        tightness: f32,
        /// How quickly the swinging dies down.
        period: f32,
    },
    /// The node. The blade of a lightsaber; its meshlets are the blade at rest.
    LightsaberBlade(Box<BladeTrail>),
}

/// A bone of a skin.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Bone {
    /// The node, by its place in [`Rig::model`](crate::Rig::model).
    pub node: u32,
    /// Takes a vertex from the space of the mesh to the space of the bone, both at rest.
    pub rotation: Quat,
    /// Moves it there after the turn.
    pub translation: Vec3,
    /// A box around the vertices it pulls at, in the space of the bone. The boxes of all bones, moved with them, hold the
    /// whole skin.
    pub bounds: Bounds,
}

/// The 176 vertices of a lightsaber's blade: its two crossed planes and the rows of its trail (K1 0x00471860).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct BladeTrail {
    /// The places in the space of the node.
    pub positions: Vec<Vec3>,
    /// The places on the texture.
    pub texture_coordinates: Vec<Vec2>,
}

/// How a mesh looks, as its file says it.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Material {
    /// The texture.
    pub texture: Option<ResRef>,
    /// The light that was computed when the game was made.
    pub lightmap: Option<ResRef>,
    /// The colour under lamps.
    pub diffuse: Vec3,
    /// The colour under ambient light.
    pub ambient: Vec3,
    /// The light it gives off at rest.
    pub self_illumination: Vec3,
    /// 1 is solid, 0 invisible, at rest.
    pub alpha: f32,
    /// Where the mesh stands in the order in which transparent ones are drawn. 0 draws it with the solid ones.
    pub transparency_hint: u32,
    /// How the texture moves over the mesh.
    pub scroll: Option<UvScroll>,
    /// Whether light beams through it.
    pub beaming: bool,
    /// Whether the texture turns with the camera.
    pub rotate_texture: bool,
    /// Whether it belongs to the background, which is drawn first.
    pub background: bool,
    /// The layer of dirt of K2.
    pub dirt: Option<Dirt>,
    /// Whether K2 leaves it out when the model is shown as a hologram.
    pub hidden_in_holograms: bool,
    /// What the file of a model of ours says. Then its colour is `diffuse`, the light it gives off `self_illumination`, and
    /// the rest means nothing.
    pub own: Option<Box<OwnMaterial>>,
}

/// What a surface of a model of ours is made of. The pictures are told by their numbers in the file of the model
/// ([`Model::picture_name`]). Numbers and pictures multiply.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct OwnMaterial {
    /// The kind of surface, by its name.
    pub kind: Option<Box<str>>,
    /// The colour, as a screen shows it.
    pub color_picture: Option<u32>,
    /// Directions in place of the normal: X along U, Y to the upper end of the picture.
    pub normal_picture: Option<u32>,
    /// How rough it is in green, how much of a metal in blue, and in red how much light from all around gets there.
    pub matter_picture: Option<u32>,
    /// Whether red means something.
    pub has_occlusion: bool,
    /// The light it gives off, as a screen shows it.
    pub glow_picture: Option<u32>,
    /// 0 is a mirror.
    pub roughness: f32,
    /// 1 is bare metal.
    pub metalness: f32,
    /// Where alpha is lower, there is a hole.
    pub holes: Option<f32>,
    /// Whether light goes through it as its alpha says.
    pub is_glass: bool,
    /// Whether it is seen from behind.
    pub two_sided: bool,
}

/// Where the parts of a mesh lie in the data of its model, in bytes from the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Geometry {
    /// How many vertices there are.
    pub vertices: u32,
    /// The positions.
    pub positions: u32,
    /// Normals and texture coordinates.
    pub surfaces: u32,
    /// The coordinates on the lightmap, when there is one.
    pub lightmap: Option<u32>,
    /// The directions a bump map refers to.
    pub tangents: Option<u32>,
    /// Weights and joints of a skin.
    pub pulls: Option<u32>,
    /// How far each vertex of cloth may swing: 0 fixes it, 255 holds it by its spring alone.
    pub constraints: Option<u32>,
    /// The meshlets of all levels of detail.
    pub meshlets: u32,
    /// Their triangles.
    pub triangles: u32,
}

/// The meshlets that show a mesh with a certain precision.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct DetailLevel {
    /// The first meshlet, counted from the mesh's own.
    pub first: u32,
    /// How many there are.
    pub count: u32,
    /// How many triangles they have.
    pub triangles: u32,
    /// How far the surface may be from the finest one, in the space of the node.
    pub error: f32,
}

/// Up to 64 vertices and 126 triangles that are drawn together.
///
/// In the data: centre and radius of a sphere around it as four `float`s; the cone as four signed bytes; the first vertex and
/// the first triangle, counted from the mesh's own; the number of vertices, the number of triangles, and two bytes of 0.
///
/// Sphere and cone hold for the vertices at rest, so they say nothing about skins and cloth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meshlet {
    /// The middle of a sphere around the vertices.
    pub center: Vec3,
    /// Its radius.
    pub radius: f32,
    /// Where the triangles face on the whole, and how far they turn away from there: every one of them turns its back to an
    /// eye at `e` when `dot(center - e, axis) >= limit * length(center - e) + radius`, with all four divided by 127. A limit
    /// of 127 says that this never happens.
    pub cone: [i8; 4],
    /// The first vertex, counted from the mesh's own.
    pub first_vertex: u32,
    /// The first triangle, counted from the mesh's own.
    pub first_triangle: u32,
    /// How many vertices it has.
    pub vertices: u8,
    /// How many triangles.
    pub triangles: u8,
}

/// Triangles that throw a shadow volume (K1 0x00474220).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Caster {
    /// The node, by its place in [`Rig::model`](crate::Rig::model).
    pub node: u32,
    /// Whether the volume isn't cut off at the far plane.
    pub beaming: bool,
    /// The vertices, in the space of the node.
    pub positions: Vec<Vec3>,
    /// The triangles.
    pub faces: Vec<CasterFace>,
}

/// A triangle of a [`Caster`].
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct CasterFace {
    /// Its vertices.
    pub vertices: [u16; 3],
    /// The triangle behind each edge, starting with the edge from the first to the second vertex.
    pub neighbours: [Option<u16>; 3],
    /// Where it faces.
    pub normal: Vec3,
    /// The distance of its plane from the origin, against the normal.
    pub distance: f32,
}

/// A box and a sphere around the same middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Bounds {
    /// The smallest coordinates.
    pub min: Vec3,
    /// The largest coordinates.
    pub max: Vec3,
    /// How far the farthest point is from the middle of the box.
    pub radius: f32,
}

impl Model {
    /// Starts the names of our own models. A model of the games can't have such a name, so none of ours ever covers one.
    pub const OURS: &str = "own/";

    /// The name of the texture that is a picture in the file of a model of ours.
    pub fn picture_name(model: &str, number: u32) -> String {
        format!("{model}#{number}")
    }
}

impl Meshlet {
    /// How many bytes it takes in the data.
    pub const BYTES: usize = 32;
    /// The most vertices one has.
    pub const MOST_VERTICES: usize = 64;
    /// The most triangles one has.
    pub const MOST_TRIANGLES: usize = 126;
    /// Stands for a direction without a length.
    pub const NO_DIRECTION: u32 = 0x8000_8000;

    /// Reads one from the data.
    pub fn read(bytes: &[u8; Self::BYTES]) -> Self {
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let float = |at| f32::from_bits(word(at));
        Self {
            center: Vec3::new(float(0), float(4), float(8)),
            radius: float(12),
            cone: [16, 17, 18, 19].map(|at| bytes[at].cast_signed()),
            first_vertex: word(20),
            first_triangle: word(24),
            vertices: bytes[28],
            triangles: bytes[29],
        }
    }

    /// The form it has in the data.
    pub(crate) fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        let numbers = [self.center.x, self.center.y, self.center.z, self.radius].map(f32::to_bits);
        let cone = u32::from_le_bytes(self.cone.map(i8::cast_unsigned));
        let counts = u32::from_le_bytes([self.vertices, self.triangles, 0, 0]);
        let words = numbers.into_iter().chain([cone, self.first_vertex, self.first_triangle, counts]);
        for (bytes, word) in bytes.as_chunks_mut().0.iter_mut().zip(words) {
            *bytes = word.to_le_bytes();
        }
        bytes
    }
}

impl Bounds {
    /// Around some points. Without any it is empty and lies at the origin.
    pub fn around(points: impl Iterator<Item = Vec3> + Clone) -> Self {
        let mut all = points.clone();
        let Some(first) = all.next() else { return Self::default() };
        let (min, max) = all.fold((first, first), |(min, max), point| (min.min(point), max.max(point)));
        let middle = (min + max) * 0.5;
        let radius = points.map(|point| point.distance_squared(middle)).fold(0.0, f32::max).sqrt();
        Self { min, max, radius }
    }

    /// The middle of the box and of the sphere.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// The corners of the box.
    pub(crate) fn corners(&self) -> [Vec3; 8] {
        let side = |corner: usize, axis: usize| if corner >> axis & 1 == 0 { self.min[axis] } else { self.max[axis] };
        std::array::from_fn(|corner| Vec3::new(side(corner, 0), side(corner, 1), side(corner, 2)))
    }
}
