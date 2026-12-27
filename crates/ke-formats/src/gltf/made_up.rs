//! Made-up files for tests of this crate and of others.

use std::fmt::Write;

/// A model of squares, each with a material of its own.
#[derive(Clone, Debug, Default)]
pub struct Squares {
    /// Each one's node: its name, and what else JSON says of it, such as `"translation": [0, 1, 0]`.
    pub nodes: Vec<(&'static str, &'static str)>,
    /// What JSON says of each one's material.
    pub materials: Vec<&'static str>,
    /// The files of the pictures. Texture 0 shows the first.
    pub pictures: Vec<Vec<u8>>,
}

impl Squares {
    /// The file. A square has sides of 2 m, lies around its node and faces up. Its picture's upper end lies at the back,
    /// which is Y in the game.
    pub fn file(&self) -> Vec<u8> {
        let mut data = Vec::new();
        let corners = [[-1.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0_f32]];
        data.extend(corners.as_flattened().iter().flat_map(|part| part.to_le_bytes()));
        data.extend([[0.0, 1.0, 0.0_f32]; 4].as_flattened().iter().flat_map(|part| part.to_le_bytes()));
        data.extend([0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0_f32].iter().flat_map(|part| part.to_le_bytes()));
        data.extend([0, 1, 2, 0, 2, 3_u16].iter().flat_map(|corner| corner.to_le_bytes()));
        let mut views = r#"{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48},
            {"buffer":0,"byteOffset":96,"byteLength":32},{"buffer":0,"byteOffset":128,"byteLength":12}"#
            .to_owned();
        for picture in &self.pictures {
            let _ = write!(views, r#",{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#, data.len(), picture.len());
            data.extend(picture);
            data.resize(data.len().next_multiple_of(4), 0);
        }
        let list = |items: Vec<String>| items.join(",");
        let each = |text: fn(usize) -> String| list((0..self.pictures.len()).map(text).collect());
        let nodes = self.nodes.iter().enumerate().map(|(mesh, (name, more))| {
            let more = if more.is_empty() { String::new() } else { format!(",{more}") };
            format!(r#"{{"name":"{name}","mesh":{mesh}{more}}}"#)
        });
        let meshes = (0..self.nodes.len()).map(|mesh| {
            let material = if mesh < self.materials.len() { format!(r#","material":{mesh}"#) } else { String::new() };
            format!(
                r#"{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}},"indices":3{material}}}]}}"#
            )
        });
        let roots = list((0..self.nodes.len()).map(|node| node.to_string()).collect());
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[{roots}]}}],"nodes":[{}],"meshes":[{}],
            "materials":[{}],"accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"}},
            {{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}},
            {{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"}},
            {{"bufferView":3,"componentType":5123,"count":6,"type":"SCALAR"}}],
            "bufferViews":[{views}],"buffers":[{{"byteLength":{}}}],"textures":[{}],"images":[{}]}}"#,
            list(nodes.collect()),
            list(meshes.collect()),
            self.materials.iter().map(|material| format!("{{{material}}}")).collect::<Vec<_>>().join(","),
            data.len(),
            each(|picture| format!(r#"{{"source":{picture}}}"#)),
            each(|picture| format!(r#"{{"bufferView":{},"mimeType":"image/png"}}"#, picture + 4)),
        );
        glb(&json, &data)
    }
}

/// A file from its text and its numbers.
pub fn glb(json: &str, data: &[u8]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut file = b"glTF".to_vec();
    let length = 28 + json.len() + data.len();
    file.extend([2, length as u32, json.len() as u32].into_iter().flat_map(u32::to_le_bytes));
    file.extend(b"JSON");
    file.extend(json);
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(b"BIN\0");
    file.extend(data);
    file
}

/// A picture as a PNG file: red, green, blue and alpha of every pixel, the highest row first.
pub fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut rows = Vec::new();
    for y in 0..height {
        rows.push(0);
        (0..width).for_each(|x| rows.extend(pixel(x, y)));
    }
    let mut packed = vec![0x78, 0x01];
    let mut blocks = rows.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        packed.push(u8::from(blocks.peek().is_none()));
        packed.extend([block.len() as u16, !(block.len() as u16)].into_iter().flat_map(u16::to_le_bytes));
        packed.extend(block);
    }
    packed.extend([0; 4]);
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    for (kind, data) in [(b"IHDR", head), (b"IDAT", packed), (b"IEND", Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(kind);
        file.extend(data);
        // Readers of ours don't look at the check numbers.
        file.extend([0; 4]);
    }
    file
}
