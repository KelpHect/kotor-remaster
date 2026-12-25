//! Draws a drawing list in software, the way the graphics card would.

use std::fs;
use std::io;
use std::path::Path;

use ke_frame::{Blend, DrawItem, DrawList, ImageId, Quad};
use ke_math::Vec2;

/// Pixels in rows from the top, four bytes each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub size: [u32; 2],
    pub pixels: Vec<[u8; 4]>,
}

impl Picture {
    pub fn new(size: [u32; 2], color: [u8; 4]) -> Self {
        Self { size, pixels: vec![color; (size[0] * size[1]) as usize] }
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        self.pixels[(y * self.size[0] + x) as usize]
    }

    /// The color of a place, from 0 to 1. The edge goes on outside.
    fn sample(&self, uv: Vec2, is_smooth: bool) -> [f32; 4] {
        let place = uv * Vec2::new(self.size[0] as f32, self.size[1] as f32) - Vec2::splat(0.5);
        let place = if is_smooth { place } else { Vec2::new((place.x + 0.5).floor(), (place.y + 0.5).floor()) };
        let (left, top) = (place.x.floor(), place.y.floor());
        let (right_part, lower_part) = (place.x - left, place.y - top);
        let texel = |x: f32, y: f32| {
            let x = x.clamp(0.0, self.size[0] as f32 - 1.0) as u32;
            let y = y.clamp(0.0, self.size[1] as f32 - 1.0) as u32;
            self.at(x, y).map(|part| f32::from(part) / 255.0)
        };
        let mix = |a: [f32; 4], b: [f32; 4], part: f32| [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * part);
        let upper = mix(texel(left, top), texel(left + 1.0, top), right_part);
        let lower = mix(texel(left, top + 1.0), texel(left + 1.0, top + 1.0), right_part);
        mix(upper, lower, lower_part)
    }

    /// Writes it as a PNG file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut rows = Vec::with_capacity(self.pixels.len() * 3 + self.size[1] as usize);
        for row in self.pixels.chunks(self.size[0] as usize) {
            rows.push(0);
            rows.extend(row.iter().flat_map(|pixel| &pixel[..3]));
        }
        let mut head = Vec::new();
        head.extend(self.size.iter().flat_map(|side| side.to_be_bytes()));
        head.extend([8, 2, 0, 0, 0]);
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in [(b"IHDR", head), (b"IDAT", stored(&rows)), (b"IEND", Vec::new())] {
            file.extend((data.len() as u32).to_be_bytes());
            let start = file.len();
            file.extend(kind);
            file.extend(data);
            file.extend(crc(&file[start..]).to_be_bytes());
        }
        fs::write(path, file)
    }
}

/// Bytes in the zlib format without any compression.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let mut data = vec![0x78, 0x01];
    let mut blocks = bytes.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = bytes.iter().fold((1_u32, 0_u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65521;
        (a, (b + a) % 65521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    data
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| crc >> 1 ^ if crc & 1 == 0 { 0 } else { 0xEDB8_8320 })
    })
}

/// Paints a list over a picture. `picture_of` finds the pictures by their numbers.
pub fn paint<'a>(target: &mut Picture, list: &DrawList, picture_of: impl Fn(ImageId) -> &'a Picture) {
    for item in &list.items {
        match item {
            DrawItem::Quad(quad) => paint_quad(target, quad, quad.image.map(&picture_of)),
            // A plain area stands for a 3D picture.
            DrawItem::Stage(view) => {
                let [min, max] = [view.place.min, view.place.max];
                let corners = [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)];
                let quad = Quad {
                    corners,
                    uv: corners,
                    image: None,
                    is_smooth: false,
                    color: [30, 40, 70, 255],
                    blend: Blend::Alpha,
                    clip: view.clip,
                };
                paint_quad(target, &quad, None);
            }
        }
    }
}

fn paint_quad(target: &mut Picture, quad: &Quad, image: Option<&Picture>) {
    let [origin, down, _, right] = quad.corners;
    let (across, along) = (right - origin, down - origin);
    let area = across.perp_dot(along);
    if area == 0.0 {
        return;
    }
    let min = quad.corners.into_iter().reduce(Vec2::min).unwrap_or_default().max(quad.clip.min).max(Vec2::ZERO);
    let size = Vec2::new(target.size[0] as f32, target.size[1] as f32);
    let max = quad.corners.into_iter().reduce(Vec2::max).unwrap_or_default().min(quad.clip.max).min(size);
    for y in min.y.floor() as u32..max.y.ceil().max(0.0) as u32 {
        for x in min.x.floor() as u32..max.x.ceil().max(0.0) as u32 {
            // A pixel is drawn when its middle lies inside. The left and the upper edge belong to the inside.
            let middle = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            if middle.x < min.x || middle.y < min.y || middle.x >= max.x || middle.y >= max.y {
                continue;
            }
            let s = (middle - origin).perp_dot(along) / area;
            let t = across.perp_dot(middle - origin) / area;
            if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                continue;
            }
            let uv = quad.uv[0] + (quad.uv[3] - quad.uv[0]) * s + (quad.uv[1] - quad.uv[0]) * t;
            let texel = image.map_or([1.0; 4], |image| image.sample(uv, quad.is_smooth));
            let color = [0, 1, 2, 3].map(|i| texel[i] * f32::from(quad.color[i]) / 255.0);
            let pixel = &mut target.pixels[(y * target.size[0] + x) as usize];
            for (part, new) in pixel.iter_mut().zip(&color[..3]) {
                let old = f32::from(*part) / 255.0;
                let kept = if quad.blend == Blend::Add { 1.0 } else { 1.0 - color[3] };
                *part = ((old * kept + new * color[3]) * 255.0 + 0.5) as u8;
            }
        }
    }
}
