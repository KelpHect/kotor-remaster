//! Models in the glTF 2.0 format, in its binary form (GLB). The games have none; the remaster's own models are such files.
//!
//! What comes out is in the space of the game: metres, Z up, the front to Y. In the file Y is up and the front to -Z, which is
//! what Blender writes for a model that stands in its scene as it shall stand in the game.

use ke_math::{Affine3, Mat3, Quat, Vec2, Vec3, Vec4};
use ke_reflect::json::{Json, JsonValue};

use crate::{FormatError, Reader, Result};

const FORMAT: &str = "glTF";

/// More vertices than any model needs. A damaged file could show one mesh a million times.
const MOST_VERTICES: usize = 1 << 23;

/// Extensions that a file may insist on.
const KNOWN_EXTENSIONS: [&str; 1] = ["KHR_materials_emissive_strength"];

/// A model that stands still.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gltf {
    /// The triangles of all nodes, each at its place in the model.
    pub meshes: Vec<GltfMesh>,
    /// What they are made of.
    pub materials: Vec<GltfMaterial>,
}

/// Triangles with one material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GltfMesh {
    /// Which level of detail it belongs to, 0 for the finest: 2 for everything under a root node called `lod2`.
    pub level: u32,
    /// Its place in [`Gltf::materials`]. Without one it is plain white.
    pub material: Option<usize>,
    /// Where the vertices are.
    pub positions: Vec<Vec3>,
    /// Where the surface faces at each vertex.
    pub normals: Vec<Vec3>,
    /// The place on the textures. V counts from the first row of a picture.
    pub texture_coordinates: Vec<Vec2>,
    /// Three vertices each, counter-clockwise when seen from the front.
    pub triangles: Vec<[u32; 3]>,
}

/// What a surface is made of. The numbers and the pictures multiply. Pictures are told by their number in the file, for
/// [`Gltf::picture`].
#[derive(Clone, Debug, PartialEq)]
pub struct GltfMaterial {
    /// Its name.
    pub name: String,
    /// What it is made of, as `kind` among its extras says it.
    pub kind: Option<String>,
    /// The colour as linear light, and alpha.
    pub color: Vec4,
    /// The picture with the colour, as screens show it.
    pub color_picture: Option<usize>,
    /// How rough it is: 0 is a mirror.
    pub roughness: f32,
    /// 1 for bare metal.
    pub metalness: f32,
    /// The picture with roughness in green and metalness in blue. Red says how much light from all around gets there, when
    /// `has_occlusion` is set.
    pub matter_picture: Option<usize>,
    /// Whether red of that picture means something.
    pub has_occlusion: bool,
    /// The picture with directions in place of the normal: X along U, Y to the upper end of the picture.
    pub normal_picture: Option<usize>,
    /// What it shines with by itself, as linear light.
    pub glow: Vec3,
    /// The picture for that, as screens show it.
    pub glow_picture: Option<usize>,
    /// How alpha is used.
    pub alpha: GltfAlpha,
    /// Whether it is seen from behind, too.
    pub two_sided: bool,
}

/// What alpha does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GltfAlpha {
    /// Nothing.
    Ignored,
    /// Where it is below this number, there is a hole.
    Holes(f32),
    /// Light goes through, as through glass.
    Glass,
}

impl Default for GltfMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: None,
            color: Vec4::ONE,
            color_picture: None,
            roughness: 1.0,
            metalness: 1.0,
            matter_picture: None,
            has_occlusion: false,
            normal_picture: None,
            glow: Vec3::ZERO,
            glow_picture: None,
            alpha: GltfAlpha::Ignored,
            two_sided: false,
        }
    }
}

impl Gltf {
    /// Reads a file.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged, or needs something that this reader doesn't know, such as another file.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let (text, data) = parts(bytes)?;
        let json = parse(text)?;
        let file = File { json: &json, data };
        let required = file.json.get("extensionsRequired").map(Json::items).unwrap_or_default();
        let unknown = required.iter().filter_map(Json::as_text).find(|name| !KNOWN_EXTENSIONS.contains(name));
        if let Some(name) = unknown {
            return Err(wrong(format!("it needs the extension `{name}`, which this reader doesn't know")));
        }
        let materials = file.list("materials").iter().map(|material| file.material(material)).collect::<Result<_>>()?;
        let mut this = Self { meshes: Vec::new(), materials };
        let scene = file.json.get("scene").map_or(Ok(0), |scene| index(scene, "scene"))?;
        let scene = file.item("scenes", scene)?;
        let mut is_used = vec![false; file.list("nodes").len()];
        for root in scene.get("nodes").map(Json::items).unwrap_or_default() {
            let root = index(root, "a node of the scene")?;
            let name = file.item("nodes", root)?.get("name").and_then(Json::as_text).unwrap_or_default();
            let level = name.strip_prefix("lod").and_then(|level| level.parse::<u8>().ok()).map_or(0, u32::from);
            file.node(root, (Affine3::IDENTITY, level), &mut is_used, &mut this.meshes)?;
        }
        Ok(this)
    }

    /// The file of a picture, a PNG.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged, or has no such picture, or it is of another type.
    pub fn picture(bytes: &[u8], number: usize) -> Result<&[u8]> {
        let (text, data) = parts(bytes)?;
        let json = parse(text)?;
        let file = File { json: &json, data };
        let picture = file.item("images", number)?;
        if picture.get("mimeType").and_then(Json::as_text) != Some("image/png") {
            return Err(wrong(format!("picture {number} isn't a PNG inside the file")));
        }
        let Some(view) = picture.get("bufferView") else {
            return Err(wrong(format!("picture {number} lies in another file")));
        };
        Ok(file.view(index(view, "a picture's bytes")?)?.0)
    }
}

/// The text and the numbers of a file.
fn parts(bytes: &[u8]) -> Result<(&str, &[u8])> {
    let start = Reader::new(FORMAT, bytes);
    let mut file = start.clone();
    if file.array()? != *b"glTF" {
        return Err(start.error("this isn't a binary glTF file"));
    }
    let version = file.u32()?;
    if version != 2 {
        return Err(start.error(format!("version {version} of the format")));
    }
    let length = file.u32()? as usize;
    if length != bytes.len() {
        return Err(start.error(format!("the file has {} bytes, but says {length}", bytes.len())));
    }
    let mut part = |wanted: [u8; 4]| {
        let length = file.u32()? as usize;
        let place = file.clone();
        if file.array()? != wanted {
            return Err(place.error(format!("no `{}` part here", String::from_utf8_lossy(&wanted).trim_end())));
        }
        file.bytes(length)
    };
    let text = part(*b"JSON")?;
    let data = if bytes.len() > 20 + text.len() { part(*b"BIN\0")? } else { &[] };
    let text = std::str::from_utf8(text).map_err(|_| start.error("the description isn't UTF-8"))?;
    Ok((text, data))
}

fn parse(text: &str) -> Result<Json<'_>> {
    Json::parse(text).map_err(|error| wrong(error.to_string()))
}

/// The description starts at byte 20. Where in it something is wrong, the message says by name.
fn wrong(problem: String) -> FormatError {
    FormatError { format: FORMAT, offset: 20, problem: problem.into() }
}

fn number(value: &Json<'_>, what: &str) -> Result<f32> {
    let JsonValue::Number(text) = value.value else { return Err(wrong(format!("{what} isn't a number"))) };
    text.parse().ok().filter(|number: &f32| number.is_finite()).ok_or_else(|| wrong(format!("{what} is {text}")))
}

fn index(value: &Json<'_>, what: &str) -> Result<usize> {
    let JsonValue::Number(text) = value.value else { return Err(wrong(format!("{what} isn't a number"))) };
    text.parse().map_err(|_| wrong(format!("{what} is {text}")))
}

fn numbers<const N: usize>(value: &Json<'_>, what: &str) -> Result<[f32; N]> {
    let mut all = [0.0; N];
    if value.items().len() != N {
        return Err(wrong(format!("{what} doesn't have {N} numbers")));
    }
    for (place, value) in all.iter_mut().zip(value.items()) {
        *place = number(value, what)?;
    }
    Ok(all)
}

/// Turns a vector of the file into the space of the game.
fn turned([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, -z, y)
}

#[derive(Clone, Copy)]
struct File<'a, 'd> {
    json: &'a Json<'a>,
    data: &'d [u8],
}

impl<'a, 'd> File<'a, 'd> {
    fn list(&self, name: &str) -> &'a [Json<'a>] {
        self.json.get(name).map(Json::items).unwrap_or_default()
    }

    fn item(&self, list: &str, number: usize) -> Result<&'a Json<'a>> {
        let items = self.list(list);
        items.get(number).ok_or_else(|| wrong(format!("{number} in `{list}`, which has {}", items.len())))
    }

    /// Adds the meshes of a node and of those below it.
    fn node(
        &self,
        number: usize,
        (above, level): (Affine3, u32),
        is_used: &mut [bool],
        meshes: &mut Vec<GltfMesh>,
    ) -> Result<()> {
        // Children come one below the other, so a deep chain of them would take the whole stack.
        const DEEPEST: usize = 256;
        let mut open = vec![(number, above, 0)];
        while let Some((number, above, depth)) = open.pop() {
            let node = self.item("nodes", number)?;
            if std::mem::replace(&mut is_used[number], true) || depth == DEEPEST {
                return Err(wrong(format!("node {number} hangs on two others, or too deep")));
            }
            let place = above * place(node)?;
            if !place.to_rows().as_flattened().iter().all(|part| part.is_finite()) {
                return Err(wrong(format!("the place of node {number} isn't one")));
            }
            if let Some(mesh) = node.get("mesh") {
                let mesh = self.item("meshes", index(mesh, "a node's mesh")?)?;
                for primitive in mesh.get("primitives").map(Json::items).unwrap_or_default() {
                    let mesh = self.mesh(primitive, &place, level).map_err(|error| {
                        let name = node.get("name").and_then(Json::as_text).unwrap_or("without a name");
                        FormatError { problem: format!("node `{name}`: {}", error.problem).into(), ..error }
                    })?;
                    let vertices = |mesh: &GltfMesh| mesh.positions.len().max(mesh.triangles.len());
                    if meshes.iter().map(vertices).sum::<usize>() + vertices(&mesh) > MOST_VERTICES {
                        return Err(wrong(format!("more than {MOST_VERTICES} vertices or triangles")));
                    }
                    meshes.push(mesh);
                }
            }
            for child in node.get("children").map(Json::items).unwrap_or_default() {
                open.push((index(child, "a node's child")?, place, depth + 1));
            }
        }
        Ok(())
    }

    fn mesh(&self, primitive: &Json<'_>, place: &Affine3, level: u32) -> Result<GltfMesh> {
        if let Some(mode) = primitive.get("mode")
            && index(mode, "the mode")? != 4
        {
            return Err(wrong("it isn't made of single triangles".to_owned()));
        }
        let attribute = |name: &str| primitive.get("attributes").and_then(|all| all.get(name));
        let vectors = |name: &str| {
            let accessor = attribute(name).ok_or_else(|| wrong(format!("its vertices have no {name}")))?;
            self.floats::<3>(index(accessor, name)?, "VEC3")
        };
        let positions = vectors("POSITION")?;
        let normals = vectors("NORMAL")?;
        let texture_coordinates = match attribute("TEXCOORD_0") {
            Some(accessor) => self.floats::<2>(index(accessor, "TEXCOORD_0")?, "VEC2")?,
            None => vec![[0.0; 2]; positions.len()],
        };
        let count = positions.len();
        if normals.len() != count || texture_coordinates.len() != count {
            return Err(wrong("not all its vertices have everything".to_owned()));
        }
        let corners = match primitive.get("indices") {
            Some(accessor) => self.indices(index(accessor, "indices")?)?,
            None => (0..count as u32).collect(),
        };
        if let Some(corner) = corners.iter().find(|corner| **corner as usize >= count) {
            return Err(wrong(format!("vertex {corner} of {count}")));
        }
        // A mirrored node turns front to back.
        let is_mirrored = place.matrix3.determinant() < 0.0;
        let order = |[a, b, c]: [u32; 3]| if is_mirrored { [a, c, b] } else { [a, b, c] };
        let upright = place.matrix3.inverse().transpose();
        let straight = |v: Vec3| v.normalize_or_zero();
        let material = primitive.get("material").map(|material| index(material, "a material")).transpose()?;
        if let Some(material) = material {
            self.item("materials", material)?;
        }
        Ok(GltfMesh {
            level,
            material,
            positions: positions.into_iter().map(|at| place.transform_point3(turned(at))).collect(),
            normals: normals.into_iter().map(|normal| straight(upright * turned(normal))).collect(),
            texture_coordinates: texture_coordinates.into_iter().map(Vec2::from_array).collect(),
            triangles: corners.as_chunks().0.iter().copied().map(order).collect(),
        })
    }

    /// The bytes of a view, and how far apart its items lie when it says so.
    fn view(&self, number: usize) -> Result<(&'d [u8], Option<usize>)> {
        let view = self.item("bufferViews", number)?;
        let field = |name: &str| view.get(name).map(|value| index(value, name)).transpose();
        let buffer = field("buffer")?.unwrap_or(0);
        if buffer != 0 || self.item("buffers", 0)?.get("uri").is_some() {
            return Err(wrong(format!("view {number} lies in another file")));
        }
        let start = field("byteOffset")?.unwrap_or(0);
        let length = field("byteLength")?.unwrap_or(0);
        let bytes = start.checked_add(length).and_then(|end| self.data.get(start..end));
        let bytes = bytes.ok_or_else(|| wrong(format!("view {number} doesn't fit into {} bytes", self.data.len())))?;
        Ok((bytes, field("byteStride")?))
    }

    /// The items of an accessor as bytes, `N` parts each, and the type of the parts.
    fn accessor<const N: usize>(&self, number: usize, shape: &str) -> Result<(Vec<&'d [u8]>, usize)> {
        let accessor = self.item("accessors", number)?;
        let field = |name: &str| accessor.get(name).map(|value| index(value, name)).transpose();
        let has_shape = accessor.get("type").and_then(Json::as_text) == Some(shape);
        let (true, Some(view), None) = (has_shape, field("bufferView")?, accessor.get("sparse")) else {
            return Err(wrong(format!("accessor {number} isn't a plain list of {shape}")));
        };
        let part = field("componentType")?.unwrap_or(0);
        let size = match part {
            5120 | 5121 => N,
            5122 | 5123 => 2 * N,
            5125 | 5126 => 4 * N,
            _ => return Err(wrong(format!("accessor {number} has parts of type {part}"))),
        };
        let (bytes, stride) = self.view(view)?;
        let bytes = bytes.get(field("byteOffset")?.unwrap_or(0)..).unwrap_or_default();
        let (stride, count) = (stride.unwrap_or(size), field("count")?.unwrap_or(0));
        // The last item doesn't need the gap after it.
        let fits = stride >= size
            && count.checked_mul(stride).is_some_and(|all| all <= bytes.len().saturating_add(stride - size));
        if !fits {
            return Err(wrong(format!("the {count} items of accessor {number} don't fit into its view")));
        }
        Ok(((0..count).map(|item| &bytes[item * stride..][..size]).collect(), part))
    }

    fn floats<const N: usize>(&self, number: usize, shape: &str) -> Result<Vec<[f32; N]>> {
        let (items, part) = self.accessor::<N>(number, shape)?;
        let read = |item: &[u8]| -> [f32; N] {
            std::array::from_fn(|at| match part {
                5121 => f32::from(item[at]) / 255.0,
                5123 => f32::from(u16::from_le_bytes([item[2 * at], item[2 * at + 1]])) / 65_535.0,
                _ => f32::from_le_bytes([0, 1, 2, 3].map(|byte| item[4 * at + byte])),
            })
        };
        // Parts of a direction or place are floats; only coordinates on a texture may be packed.
        if part != 5126 && !(shape == "VEC2" && matches!(part, 5121 | 5123)) {
            return Err(wrong(format!("accessor {number} has parts of type {part}, not floats")));
        }
        let items: Vec<[f32; N]> = items.into_iter().map(read).collect();
        let is_whole = items.iter().flatten().all(|number| number.is_finite());
        if is_whole { Ok(items) } else { Err(wrong(format!("accessor {number} has numbers that are none"))) }
    }

    fn indices(&self, number: usize) -> Result<Vec<u32>> {
        let (items, part) = self.accessor::<1>(number, "SCALAR")?;
        let read = |item: &[u8]| match *item {
            [byte] => byte.into(),
            [low, high] => u16::from_le_bytes([low, high]).into(),
            _ => u32::from_le_bytes([item[0], item[1], item[2], item[3]]),
        };
        if !matches!(part, 5121 | 5123 | 5125) {
            return Err(wrong(format!("accessor {number} has parts of type {part}, not whole numbers")));
        }
        Ok(items.into_iter().map(read).collect())
    }

    fn material(&self, material: &Json<'_>) -> Result<GltfMaterial> {
        let name = material.get("name").and_then(Json::as_text).unwrap_or_default().to_owned();
        let named = |error: FormatError| {
            let problem = format!("material `{name}`: {}", error.problem).into();
            FormatError { problem, ..error }
        };
        let read = || -> Result<GltfMaterial> {
            let mut this = GltfMaterial::default();
            if let Some(body) = material.get("pbrMetallicRoughness") {
                if let Some(color) = body.get("baseColorFactor") {
                    let [red, green, blue, alpha] = numbers(color, "its colour")?;
                    this.color = Vec4::new(red, green, blue, alpha);
                }
                let part = |name| body.get(name).map_or(Ok(1.0), |value| number(value, name));
                (this.roughness, this.metalness) = (part("roughnessFactor")?, part("metallicFactor")?);
                this.color_picture = self.picture_of(body.get("baseColorTexture"))?;
                this.matter_picture = self.picture_of(body.get("metallicRoughnessTexture"))?;
            }
            this.normal_picture = self.picture_of(material.get("normalTexture"))?;
            if let Some(occlusion) = self.picture_of(material.get("occlusionTexture"))? {
                if this.matter_picture.is_some_and(|matter| matter != occlusion) {
                    return Err(wrong(
                        "occlusion has to be red of the picture with roughness and metalness".to_owned(),
                    ));
                }
                (this.matter_picture, this.has_occlusion) = (Some(occlusion), true);
            }
            this.glow_picture = self.picture_of(material.get("emissiveTexture"))?;
            if let Some(glow) = material.get("emissiveFactor") {
                this.glow = Vec3::from_array(numbers(glow, "its glow")?);
            }
            let strength = material.get("extensions").and_then(|all| all.get(KNOWN_EXTENSIONS[0]));
            if let Some(strength) = strength.and_then(|strength| strength.get("emissiveStrength")) {
                this.glow *= number(strength, "the strength of its glow")?;
            }
            this.alpha = match material.get("alphaMode").and_then(Json::as_text) {
                None | Some("OPAQUE") => GltfAlpha::Ignored,
                Some("MASK") => {
                    let least = material.get("alphaCutoff").map_or(Ok(0.5), |least| number(least, "alphaCutoff"))?;
                    GltfAlpha::Holes(least)
                }
                Some("BLEND") => GltfAlpha::Glass,
                Some(other) => return Err(wrong(format!("alpha mode `{other}`"))),
            };
            this.two_sided = material.get("doubleSided").is_some_and(|value| value.value == JsonValue::Bool(true));
            this.kind =
                material.get("extras").and_then(|extras| extras.get("kind")).and_then(Json::as_text).map(Into::into);
            Ok(this)
        };
        let material = read().map_err(named)?;
        Ok(GltfMaterial { name, ..material })
    }

    /// The number of the picture that a texture shows.
    fn picture_of(&self, texture: Option<&Json<'_>>) -> Result<Option<usize>> {
        let Some(texture) = texture else { return Ok(None) };
        if texture.get("texCoord").is_some_and(|value| value.value != JsonValue::Number("0")) {
            return Err(wrong("a texture has to use TEXCOORD_0".to_owned()));
        }
        if texture.get("extensions").is_some_and(|all| all.get("KHR_texture_transform").is_some()) {
            return Err(wrong("a texture is moved or turned; put that into TEXCOORD_0".to_owned()));
        }
        let number = texture.get("index").ok_or_else(|| wrong("a texture has no index".to_owned()))?;
        let texture = self.item("textures", index(number, "a texture")?)?;
        let picture = texture.get("source").ok_or_else(|| wrong("a texture has no picture".to_owned()))?;
        let picture = index(picture, "a picture")?;
        self.item("images", picture)?;
        Ok(Some(picture))
    }
}

/// The place of a node on the one it hangs on.
fn place(node: &Json<'_>) -> Result<Affine3> {
    // The axes of the file that point along X, Y and Z of the game, with their signs.
    let matrix = |[x, y, z]: [Vec3; 3]| Mat3::from_cols(x, -z, y);
    if let Some(all) = node.get("matrix") {
        let all: [f32; 16] = numbers(all, "a node's matrix")?;
        let column = |at: usize| turned([all[at], all[at + 1], all[at + 2]]);
        return Ok(Affine3 { matrix3: matrix([column(0), column(4), column(8)]), translation: column(12) });
    }
    let part = |name: &str, usual| node.get(name).map_or(Ok(usual), |value| numbers(value, name));
    let [x, y, z] = part("translation", [0.0; 3])?;
    let scale = part("scale", [1.0; 3])?;
    let turn: [f32; 4] = node.get("rotation").map_or(Ok([0.0, 0.0, 0.0, 1.0]), |value| numbers(value, "rotation"))?;
    let turn = Mat3::from_quat(Quat::from_xyzw(turn[0], turn[1], turn[2], turn[3]).normalize());
    let column = |axis: Vec3, size: f32| turned((axis * size).to_array());
    let columns = [column(turn.x_axis, scale[0]), column(turn.y_axis, scale[1]), column(turn.z_axis, scale[2])];
    Ok(Affine3 { matrix3: matrix(columns), translation: turned([x, y, z]) })
}

#[cfg(any(test, feature = "test-util"))]
pub mod made_up;
#[cfg(test)]
mod tests;
