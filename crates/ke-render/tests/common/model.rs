//! Made-up models of flat sheets, emitters and lights, written byte by byte as the game has them.

use ke_math::Vec3;

/// A sheet with four corners.
#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    pub texture: &'static str,
    /// Without a name there is no lightmap.
    pub lightmap: &'static str,
    /// Counter-clockwise when seen from the front.
    pub corners: [Vec3; 4],
    /// The places of the corners on the texture and on the lightmap.
    pub uv: [[f32; 2]; 4],
    /// Where its node stands in the model.
    pub position: Vec3,
    pub diffuse: Vec3,
    pub ambient: Vec3,
    pub glow: Vec3,
    pub alpha: f32,
    /// The row of `surfacemat.2da` when it is ground to walk on, which is never drawn.
    pub ground: Option<u32>,
    /// Whether nothing is seen of it but the shadow that it throws.
    pub only_shadow: bool,
    /// How far the texture moves in a second.
    pub scroll: [f32; 2],
}

impl Sheet {
    /// A square with sides of 2 m around a point, that faces up.
    pub fn floor(texture: &'static str, position: Vec3) -> Self {
        let corner = |x, y| Vec3::new(x, y, 0.0);
        Self {
            texture,
            lightmap: "",
            corners: [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)],
            uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            position,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            glow: Vec3::ZERO,
            alpha: 1.0,
            ground: None,
            only_shadow: false,
            scroll: [0.0; 2],
        }
    }
}

/// A source of particles.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub texture: &'static str,
    /// `Fountain`, `Single` or `Explosion`.
    pub update: &'static str,
    /// How a particle lies in space, such as `Normal`.
    pub shape: &'static str,
    /// `Normal`, `PunchThrough` or `Lighten`.
    pub blend: &'static str,
    /// The model that it throws instead of showing particles.
    pub chunk: &'static str,
    /// Where its node stands in the model.
    pub position: Vec3,
    /// The numbers and colours that aren't 0, by the numbers of their properties.
    pub numbers: &'static [(u32, &'static [f32])],
}

/// A light that shines five metres far and throws shadows, with one lens flare.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub texture: &'static str,
    pub position: Vec3,
    pub color: Vec3,
    /// How far away the flare can be seen.
    pub radius: f32,
    /// How large it is, and where on the line from the light through the middle of the picture.
    pub size: f32,
    pub along: f32,
}

/// What pulls at the corners of a sheet: bones that all were at the origin when the sheet was made.
#[derive(Clone, Copy, Debug)]
pub struct Skin {
    /// Where they are now.
    pub bones: [Vec3; 2],
    /// How much each of them pulls at each corner.
    pub weights: [[f32; 2]; 4],
}

struct Writer {
    mdl: Vec<u8>,
    mdx: Vec<u8>,
}

/// Several values as the bytes of a file.
macro_rules! bytes {
    ($($value:expr),* $(,)?) => {{
        let mut bytes: Vec<u8> = Vec::new();
        $(bytes.extend($value.to_le_bytes());)*
        bytes
    }};
}

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn text(text: &str) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

impl Writer {
    /// Adds a block and returns the pointer to it.
    fn add(&mut self, block: &[u8]) -> u32 {
        let pointer = self.mdl.len() as u32 - 12;
        self.mdl.extend(block);
        pointer
    }

    fn set(&mut self, block: u32, field: usize, bytes: &[u8]) {
        self.mdl[block as usize + 12 + field..][..bytes.len()].copy_from_slice(bytes);
    }

    /// Adds a list and enters pointer, count and capacity into a field.
    fn list(&mut self, block: u32, field: usize, count: usize, items: &[u8]) {
        let pointer = self.add(items);
        self.set(block, field, &bytes![pointer, count as u32, count as u32]);
    }

    fn node(&mut self, kind: u16, number: u16, position: Vec3, parent: u32, own_header: usize) -> u32 {
        let node = self.add(&vec![0; 80 + own_header]);
        self.set(node, 0, &bytes![kind, number, number, 0_u16, 0_u32, parent]);
        self.set(node, 16, &floats(position.to_array().into_iter().chain([1.0, 0.0, 0.0, 0.0])));
        node
    }

    fn sheet(&mut self, sheet: &Sheet, skin: Option<&Skin>, number: u16, parent: u32) -> u32 {
        let (kind, header) = match (skin, sheet.ground) {
            (Some(_), _) => (0x61, 432),
            (None, Some(_)) => (0x221, 336),
            (None, None) => (0x21, 332),
        };
        self.sheet_of(kind, header, sheet, skin, number, parent)
    }

    /// A sheet whose node is of a kind with a header of so many bytes.
    fn sheet_of(
        &mut self,
        kind: u16,
        header: usize,
        sheet: &Sheet,
        skin: Option<&Skin>,
        number: u16,
        parent: u32,
    ) -> u32 {
        let stride = if skin.is_some() { 72_u32 } else { 40 };
        let node = self.node(kind, number, sheet.position, parent, header);
        let mesh = node + 80;
        let [a, b, c, _] = sheet.corners;
        let normal = (b - a).cross(c - a).normalize();
        let mut faces = Vec::new();
        const NOBODY: u16 = u16::MAX;
        for (triangle, behind) in [([0_u16, 1, 2], [NOBODY, NOBODY, 1]), ([0, 2, 3], [0, NOBODY, NOBODY])] {
            faces.extend(floats(normal.to_array().into_iter().chain([-normal.dot(a)])));
            faces.extend(bytes![sheet.ground.unwrap_or(0)]);
            faces.extend(behind.into_iter().chain(triangle).flat_map(u16::to_le_bytes));
        }
        self.list(mesh, 8, 2, &faces);
        if sheet.ground.is_some() {
            let leaves =
                [0_u32, 1].map(|face| self.add(&[floats([0.0; 6]), bytes![0_u32, 0_u32, face, 0_u32]].concat()));
            let tree = self.add(&[floats([0.0; 6]), bytes![leaves[0], leaves[1], u32::MAX, 0_u32]].concat());
            self.set(mesh, 332, &bytes![tree]);
        }
        self.set(mesh, 60, &floats([sheet.diffuse, sheet.ambient].into_iter().flat_map(Vec3::to_array)));
        self.set(mesh, 88, &text(sheet.texture));
        self.set(mesh, 120, &text(if sheet.lightmap.is_empty() { "NULL" } else { sheet.lightmap }));
        if sheet.scroll != [0.0; 2] {
            self.set(mesh, 232, &bytes![1_u32]);
            self.set(mesh, 236, &floats(sheet.scroll));
        }
        let none = u32::MAX;
        self.set(mesh, 252, &bytes![stride, 0x27_u32, 0_u32, 12_u32, none, 24_u32, 32_u32, none, none, none, none]);
        self.set(mesh, 304, &bytes![4_u16, 2_u16, u8::from(!sheet.lightmap.is_empty())]);
        self.set(mesh, 311, &[u8::from(sheet.only_shadow), 0, u8::from(!sheet.only_shadow)]);
        let first = self.mdx.len() as u32;
        self.set(mesh, 324, &bytes![first]);
        for (index, (corner, [u, v])) in sheet.corners.into_iter().zip(sheet.uv).enumerate() {
            self.mdx.extend(floats([corner, normal].into_iter().flat_map(Vec3::to_array).chain([u, v, u, v])));
            if let Some(skin) = skin {
                let [first, second] = skin.weights[index];
                self.mdx.extend(floats([first, second, 0.0, 0.0, 0.0, 1.0, -1.0, -1.0]));
            }
        }
        if skin.is_some() {
            let own = mesh + 332;
            self.set(own, 12, &bytes![40_u32, 56_u32]);
            // The root and the skin itself are no bones; the two nodes after them are.
            self.list(own, 20, 4, &floats([-1.0, -1.0, 0.0, 1.0]));
            self.list(own, 28, 4, &floats([1.0, 0.0, 0.0, 0.0].repeat(4)));
            self.list(own, 40, 4, &floats([0.0; 12]));
        }
        self.constants(node, &[(100, &sheet.glow.to_array()), (132, &[sheet.alpha])]);
        node
    }

    /// Gives a node values that never change: tracks with a single key.
    fn constants(&mut self, node: u32, values: &[(u32, &[f32])]) {
        let (mut controllers, mut data) = (Vec::new(), Vec::new());
        for (property, value) in values {
            let first = data.len() as u16;
            controllers.extend(bytes![*property, -1_i16, 1_u16, first, first + 1, value.len() as u32]);
            data.push(0.0);
            data.extend_from_slice(value);
        }
        self.list(node, 56, values.len(), &controllers);
        self.list(node, 68, data.len(), &floats(data));
    }

    fn lamp(&mut self, lamp: &Lamp, number: u16, parent: u32) -> u32 {
        let node = self.node(3, number, lamp.position, parent, 92);
        let light = node + 80;
        self.set(light, 0, &floats([lamp.radius]));
        self.list(light, 16, 1, &floats([lamp.size]));
        self.list(light, 28, 1, &floats([lamp.along]));
        self.list(light, 40, 1, &floats([0.0; 3]));
        let texture = self.add(&text(lamp.texture));
        self.list(light, 52, 1, &bytes![texture]);
        // It shines on everything.
        self.set(light, 72, &bytes![1_u32, 0_u32, 1_u32]);
        self.constants(node, &[(76, &lamp.color.to_array())]);
        node
    }

    fn source(&mut self, source: &Source, number: u16, parent: u32) -> u32 {
        let node = self.node(5, number, source.position, parent, 224);
        let emitter = node + 80;
        self.set(emitter, 20, &bytes![1_u32, 1_u32]);
        for (field, word) in [(32, source.update), (64, source.shape), (96, source.blend), (128, source.texture)] {
            self.set(emitter, field, &text(word));
        }
        self.set(emitter, 160, &text(source.chunk)[..16]);
        self.constants(node, source.numbers);
        node
    }
}

/// The two files of a model with these sheets.
pub fn model(sheets: &[Sheet]) -> [Vec<u8>; 2] {
    model_with(sheets, &[], &[])
}

/// The two files of a model with these sheets, emitters and lights.
pub fn model_with(sheets: &[Sheet], sources: &[Source], lamps: &[Lamp]) -> [Vec<u8>; 2] {
    write(|w, root| {
        let sheets = sheets.iter().zip(1..).map(|(sheet, number)| w.sheet(sheet, None, number, root));
        let mut children: Vec<u32> = sheets.collect();
        let first = children.len() as u16 + 1;
        children.extend(sources.iter().zip(first..).map(|(source, number)| w.source(source, number, root)));
        let first = children.len() as u16 + 1;
        children.extend(lamps.iter().zip(first..).map(|(lamp, number)| w.lamp(lamp, number, root)));
        children
    })
}

/// The two files of a thing to use, which throws shadows.
pub fn placeable(sheets: &[Sheet]) -> [Vec<u8>; 2] {
    let [mut mdl, mdx] = model(sheets);
    mdl[92] = 0x20;
    [mdl, mdx]
}

/// The two files of a model with one sheet of cloth. `holds` says for each corner how hard its spring pulls, from 0 to 255,
/// though 0 fixes it. No corner goes farther than half a metre, and none swings for longer than a second.
pub fn cloth(sheet: &Sheet, holds: [f32; 4]) -> [Vec<u8>; 2] {
    write(|w, root| {
        let node = w.sheet_of(0x121, 360, sheet, None, 1, root);
        let own = node + 80 + 332;
        w.list(own, 0, 4, &floats(holds));
        w.set(own, 12, &floats([0.5, 100.0, 10.0]));
        let positions = w.add(&floats(sheet.corners.into_iter().flat_map(Vec3::to_array)));
        w.set(own, 24, &bytes![positions]);
        vec![node]
    })
}

/// The two files of a model with one sheet that follows two bones.
pub fn skin(sheet: &Sheet, skin: &Skin) -> [Vec<u8>; 2] {
    write(|w, root| {
        let sheet = w.sheet(sheet, Some(skin), 1, root);
        let [first, second] = skin.bones;
        vec![sheet, w.node(1, 2, first, root, 0), w.node(1, 3, second, root, 0)]
    })
}

/// The two files of a model. `children` writes the nodes below the root and returns the pointers to them.
fn write(children: impl FnOnce(&mut Writer, u32) -> Vec<u32>) -> [Vec<u8>; 2] {
    let mut w = Writer { mdl: vec![0; 12], mdx: Vec::new() };
    let header = w.add(&[0; 196]);
    w.set(header, 0, &bytes![0x0041_3670_u32]);
    w.set(header, 8, &text("made_up"));
    w.set(header, 80, &[0, 0, 0, 1]);
    w.set(header, 132, &floats([1.0]));
    w.set(header, 136, &text("NULL"));
    let root = w.node(1, 0, Vec3::ZERO, 0, 0);
    let children = children(&mut w, root);
    let pointers: Vec<u8> = children.iter().flat_map(|child| child.to_le_bytes()).collect();
    w.list(root, 44, children.len(), &pointers);
    w.set(header, 40, &bytes![root]);
    w.set(header, 168, &bytes![root]);
    let names: Vec<u8> =
        (0..=children.len()).flat_map(|i| w.add(format!("node{i}\0").as_bytes()).to_le_bytes()).collect();
    w.list(header, 184, children.len() + 1, &names);
    let sizes = bytes![0_u32, w.mdl.len() as u32 - 12, w.mdx.len() as u32];
    w.mdl[..12].copy_from_slice(&sizes);
    [w.mdl, w.mdx]
}
