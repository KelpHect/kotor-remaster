//! A small model with a node of every kind, written byte by byte.

use crate::Game;

/// The two files of a model.
pub struct ModelFiles {
    pub mdl: Vec<u8>,
    pub mdx: Vec<u8>,
}

/// A track of a node: property, field it is added to, columns, times and values as bits.
type Track<'a> = (u32, i16, u8, &'a [f32], &'a [u32]);

struct Writer {
    game: Game,
    files: ModelFiles,
    names: Vec<&'static str>,
}

/// Several values as the bytes of a file.
macro_rules! bytes {
    ($($value:expr),* $(,)?) => {{
        let mut bytes: Vec<u8> = Vec::new();
        $(bytes.extend($value.to_le_bytes());)*
        bytes
    }};
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn text<const N: usize>(text: &str) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

impl Writer {
    /// Adds a block and returns the pointer to it.
    fn add(&mut self, block: &[u8]) -> u32 {
        let pointer = self.files.mdl.len() as u32 - 12;
        self.files.mdl.extend(block);
        pointer
    }

    fn set(&mut self, block: u32, field: usize, bytes: &[u8]) {
        self.files.mdl[block as usize + 12 + field..][..bytes.len()].copy_from_slice(bytes);
    }

    /// Adds a list and enters pointer, count and capacity into a field.
    fn list(&mut self, block: u32, field: usize, count: usize, items: &[u8]) {
        let pointer = self.add(items);
        self.set(block, field, &bytes![pointer, count as u32, count as u32]);
    }

    fn node(&mut self, kind: u16, part: u16, name: &'static str, parent: u32, own_header: usize) -> u32 {
        let node = self.add(&vec![0; 80 + own_header]);
        self.set(node, 0, &bytes![kind, part, self.names.len() as u16, 0_u16, 0_u32, parent]);
        self.set(node, 16, &floats(&[f32::from(part), 0.5, -1.0, 1.0, 0.0, 0.0, 0.0]));
        self.names.push(name);
        node
    }

    fn children(&mut self, node: u32, children: &[u32]) {
        let items: Vec<u8> = children.iter().flat_map(|child| child.to_le_bytes()).collect();
        self.list(node, 44, children.len(), &items);
    }

    fn tracks(&mut self, node: u32, tracks: &[Track<'_>]) {
        let (mut data, mut entries): (Vec<u32>, Vec<u8>) = (Vec::new(), Vec::new());
        for (property, field, columns, times, values) in tracks {
            let (first_time, first_value) = (data.len() as u16, (data.len() + times.len()) as u16);
            data.extend(times.iter().map(|time| time.to_bits()));
            data.extend_from_slice(values);
            entries.extend(bytes![*property, *field, times.len() as u16, first_time, first_value, u32::from(*columns)]);
        }
        self.list(node, 56, tracks.len(), &entries);
        let count = data.len();
        let data: Vec<u8> = data.iter().flat_map(|value| value.to_le_bytes()).collect();
        self.list(node, 68, count, &data);
    }

    /// A mesh of a square: four vertices and two triangles. Its vertices have two pairs of texture coordinates and
    /// `extra` more floats each.
    fn mesh(&mut self, kind: u16, part: u16, name: &'static str, parent: u32, own: usize, extra: &[[f32; 9]]) -> u32 {
        let length = if self.game == Game::K1 { 332 } else { 340 };
        let node = self.node(kind, part, name, parent, length + own);
        let mesh = node + 80;
        let mut faces = Vec::new();
        for (triangle, neighbour) in [([0_u16, 1, 2], 1_u16), ([0, 2, 3], 0)] {
            faces.extend(floats(&[0.0, 0.0, 1.0, -2.0]));
            faces.extend(bytes![7_u32, u16::MAX, u16::MAX, neighbour, triangle[0], triangle[1], triangle[2]]);
        }
        self.list(mesh, 8, 2, &faces);
        self.set(mesh, 20, &floats(&[0.0, 0.0, 0.0, 1.0, 1.0, 2.0]));
        self.set(mesh, 60, &floats(&[0.5, 0.6, 0.7, 0.1, 0.2, 0.3]));
        self.set(mesh, 84, &bytes![3_u32]);
        self.set(mesh, 88, &text::<32>("Tar_Wall01"));
        self.set(mesh, 120, &text::<32>("NULL"));
        let stride: u32 = 40 + if extra.is_empty() { 0 } else { 36 };
        let first = self.files.mdx.len() as u32;
        let none = u32::MAX;
        let tangents = if kind == 0x21 { 40 } else { none };
        self.set(mesh, 252, &bytes![stride, 0x27_u32, 0_u32, 12_u32, none, 24_u32, 32_u32, none, none, tangents, none]);
        self.set(mesh, 304, &bytes![4_u16, 2_u16]);
        self.set(mesh, 313, &[1]);
        self.set(mesh, if self.game == Game::K1 { 324 } else { 332 }, &bytes![first]);
        for (i, [x, y]) in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into_iter().enumerate() {
            self.files.mdx.extend(floats(&[x, y, 2.0, 0.0, 0.0, 1.0, x, 1.0 - y, x * 0.5, y * 0.5]));
            self.files.mdx.extend(extra.get(i).map_or(Vec::new(), |extra| floats(extra)));
        }
        // The file has one more vertex than the mesh.
        self.files.mdx.extend(vec![0; stride as usize]);
        node
    }
}

/// The files of a model for this game. The tests say what is in it.
pub fn model(game: Game) -> ModelFiles {
    let mark = if game == Game::K1 { 0x0041_3670_u32 } else { 0x0041_6310 };
    let own = if game == Game::K1 { 332 } else { 340 };
    let mut w = Writer { game, files: ModelFiles { mdl: vec![0; 12], mdx: Vec::new() }, names: Vec::new() };
    let header = w.add(&[0; 196]);
    w.set(header, 0, &bytes![mark]);
    w.set(header, 8, &text::<32>("Test_Model"));
    w.set(header, 80, &[4, 2, 0, 1]);
    w.set(header, 132, &floats(&[1.06]));
    w.set(header, 136, &text::<32>("S_Female02"));

    let one = 1.0_f32.to_bits();
    let root = w.node(1, 0, "Test_Model", 0, 0);
    let bone = w.node(1, 1, "Hip_g", root, 0);
    let end = w.node(1, 2, "Knee_g", bone, 0);
    w.children(bone, &[end]);

    let wall = w.mesh(0x21, 3, "wall", root, 0, &[[0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]; 4]);
    w.set(wall + 80, 120, &text::<32>("m01aa_01a_lm0"));
    w.set(wall + 80, 232, &bytes![1_u32, 0.25_f32, -0.5_f32, 0.1_f32, 2.0_f32]);
    w.set(wall + 80, 308, &[1, 0, 0, 1, 0, 1]);
    if game == Game::K2 {
        w.set(wall + 80, 314, &bytes![1_u16, 3_u16, 2_u16, 1_u16]);
    }
    w.tracks(wall, &[(100, -1, 3, &[0.0], &[one, one, 0]), (132, -1, 1, &[0.0], &[0.5_f32.to_bits()])]);

    // Four weights and four joints for each vertex, then a float that nothing uses. The third joint isn't one.
    let pulls = [0.75, 0.25, 0.0, 0.0, 1.0, 0.0, -1.0, -1.0, 0.0];
    let skin = w.mesh(0x61, 4, "body", root, 100, &[pulls; 4]);
    w.set(skin + 80 + own, 12, &bytes![40_u32, 56_u32]);
    // Hip and knee are the bones 1 and 0; the other nodes are none.
    w.list(skin + 80 + own, 20, 4, &floats(&[-1.0, 1.0, 0.0, -1.0]));
    let turns: Vec<f32> = (0..4).flat_map(|node| [1.0, 0.0, 0.0, node as f32 * 0.001]).collect();
    w.list(skin + 80 + own, 28, 4, &floats(&turns));
    w.list(skin + 80 + own, 40, 4, &floats(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0]));

    let cloth = w.mesh(0x121, 5, "cape", root, 28, &[]);
    w.list(cloth + 80 + own, 0, 4, &floats(&[0.0, 10.0, 200.0, 255.0]));
    w.set(cloth + 80 + own, 12, &floats(&[0.5, 2.0, 3.0]));

    let floor = w.mesh(0x221, 6, "floor", root, 4, &[]);
    let boxes = [(0, 0, 0_u32), (0, 0, 1)].map(|(left, right, face): (u32, u32, u32)| {
        let block = [floats(&[0.0, 0.0, 2.0, 1.0, 1.0, 2.0]), bytes![left, right, face, 0_u32]].concat();
        w.add(&block)
    });
    let top = [floats(&[0.0, 0.0, 2.0, 1.0, 1.0, 2.0]), bytes![boxes[0], boxes[1], u32::MAX, 1_u32]].concat();
    let top = w.add(&top);
    w.set(floor + 80 + own, 0, &bytes![top]);

    let blade = w.mesh(0x821, 7, "blade", root, 20, &[]);
    w.set(blade + 80, 304, &bytes![176_u16]);
    for (field, size) in [(0, 3), (4, 2), (8, 3)] {
        let values: Vec<f32> = (0..176 * size).map(|i| i as f32).collect();
        let pointer = w.add(&floats(&values));
        w.set(blade + 80 + own, field, &bytes![pointer]);
    }

    let lamp = w.node(3, 8, "lamp", root, 92);
    w.set(lamp + 80, 0, &floats(&[5.0]));
    w.list(lamp + 80, 16, 1, &floats(&[0.3]));
    w.list(lamp + 80, 28, 1, &floats(&[0.8]));
    w.list(lamp + 80, 40, 1, &floats(&[0.1, 0.2, 0.3]));
    let flare = w.add(&text::<12>("lens_flare1"));
    w.list(lamp + 80, 52, 1, &bytes![flare]);
    w.set(lamp + 80, 64, &bytes![2_u32, 0_u32, 1_u32, 1_u32, 1_u32, 0_u32, 1_u32]);
    w.tracks(lamp, &[(76, -1, 3, &[0.0], &[one, 0, 0]), (88, -1, 1, &[0.0], &[7.5_f32.to_bits()])]);

    let sparks = w.node(5, 9, "sparks", root, 224);
    w.set(sparks + 80, 0, &floats(&[0.1, 2.0, 3.0]));
    w.set(sparks + 80, 12, &bytes![4_u32, 5_u32, 4_u32, 2_u32, 1_u32]);
    for (field, word) in [(32, "Explosion"), (64, "Billboard_to_Local_Z"), (96, "PunchThrough"), (128, "fx_spark")] {
        w.set(sparks + 80, field, &text::<32>(word));
    }
    w.set(sparks + 80, 160, &text::<16>("v_chunk"));
    w.set(sparks + 80, 176, &bytes![1_u32, 0_u32, 6_u16]);
    w.set(sparks + 80, 186, &[1]);
    w.set(sparks + 80, 187, &text::<32>("NULL"));
    w.set(sparks + 80, 220, &bytes![0x1111_u32]);
    let target = w.node(0x11, 10, "target", sparks, 36);
    w.children(sparks, &[target]);
    let hook = w.node(0x11, 11, "hook", root, 36);
    w.set(hook + 80, 0, &text::<32>("plc_bench"));
    w.set(hook + 80, 32, &bytes![1_u32]);
    let camera = w.node(9, 12, "camera", root, 0);
    w.children(root, &[bone, wall, skin, cloth, floor, blade, lamp, sparks, hook, camera]);

    // A clip for the hip and the knee.
    let clip = w.add(&[0; 136]);
    w.set(clip, 8, &text::<32>("Walk"));
    w.set(clip, 80, &floats(&[1.5, 0.25]));
    let clip_root = w.node(1, 0, "Test_Model", 0, 0);
    let clip_hip = w.node(1, 1, "Hip_g", clip_root, 0);
    let clip_knee = w.node(1, 2, "Knee_g", clip_hip, 0);
    w.children(clip_root, &[clip_hip]);
    w.children(clip_hip, &[clip_knee]);
    let turn = [0.0_f32, 0.0, 0.0, 1.0].map(f32::to_bits);
    let line: Vec<u32> = [1.0_f32, 2.0, 3.0, 4.0, 5.0, 6.0].map(f32::to_bits).to_vec();
    let curve: Vec<u32> = (0..9).map(|value| (value as f32).to_bits()).collect();
    w.tracks(clip_hip, &[(8, 16, 3, &[0.0, 1.5], &line), (20, 28, 4, &[0.0], &turn)]);
    w.tracks(
        clip_knee,
        &[(8, 16, 0x13, &[0.5], &curve), (20, 28, 2, &[0.0], &[0x7fff_fbff]), (36, -1, 1, &[0.0], &[one])],
    );
    let mut events = Vec::new();
    for (time, name) in [(0.0_f32, "snd_footstep"), (0.75, "hit")] {
        events.extend(time.to_le_bytes());
        events.extend(text::<32>(name));
    }
    w.list(clip, 120, 2, &events);
    w.set(clip, 40, &bytes![clip_root]);

    w.list(header, 88, 1, &bytes![clip]);
    w.set(header, 40, &bytes![root]);
    w.set(header, 168, &bytes![bone]);
    let names: Vec<u32> = w.names.clone().iter().map(|name| w.add(&[name.as_bytes(), &[0]].concat())).collect();
    let pointers: Vec<u8> = names.iter().flat_map(|name| name.to_le_bytes()).collect();
    w.list(header, 184, names.len(), &pointers);
    let sizes = bytes![0_u32, w.files.mdl.len() as u32 - 12, w.files.mdx.len() as u32];
    w.files.mdl[..12].copy_from_slice(&sizes);
    w.files
}
