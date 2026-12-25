//! Draws a drawing list in software, the way the graphics card would.

use std::fs;
use std::io;
use std::path::Path;

use ke_frame::{Blend, DrawItem, DrawList, Filter, ImageId, Quad};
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

    /// The color of a place, given in pixels, from 0 to 1. Only the part from `min` to `max` is read, and its edge goes on
    /// outside of it.
    fn sample(&self, place: Vec2, [min, max]: [Vec2; 2], filter: Filter) -> [f32; 4] {
        // The pixel before a place, and how much it and its neighbours count.
        let along = |place: f32| {
            let first = (place - 0.5).floor();
            let t = place - 0.5 - first;
            let weights = match filter {
                Filter::Nearest if t < 0.5 => [0.0, 1.0, 0.0, 0.0],
                Filter::Nearest => [0.0, 0.0, 1.0, 0.0],
                Filter::Linear => [0.0, 1.0 - t, t, 0.0],
                Filter::Sharp => [
                    t * (-0.5 + t * (1.0 - 0.5 * t)),
                    1.0 + t * t * (1.5 * t - 2.5),
                    t * (0.5 + t * (2.0 - 1.5 * t)),
                    t * t * (0.5 * t - 0.5),
                ],
            };
            (-1..3).map(move |step| first as i32 + step).zip(weights).filter(|(_, weight)| *weight != 0.0)
        };
        let [min, max] = [min, max].map(|corner| [corner.x.round() as i32, corner.y.round() as i32]);
        let mut sum = [0.0; 4];
        let mut all = 0.0;
        for (y, down) in along(place.y) {
            for (x, across) in along(place.x) {
                let texel = self.at(x.clamp(min[0], max[0] - 1) as u32, y.clamp(min[1], max[1] - 1) as u32);
                let alpha = f32::from(texel[3]) / 255.0;
                let share = down * across * if filter == Filter::Sharp { alpha } else { 1.0 };
                all += share;
                for (sum, part) in sum.iter_mut().zip(texel) {
                    *sum += share * f32::from(part) / 255.0;
                }
                if filter == Filter::Sharp {
                    // The alpha itself isn't weighted by alpha.
                    sum[3] += down * across * alpha - share * alpha;
                }
            }
        }
        if all > 0.0 {
            for part in &mut sum[..3] {
                *part = (*part / all).clamp(0.0, 1.0);
            }
        }
        sum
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
                    filter: Filter::Linear,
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
            let texel = image.map_or([1.0; 4], |image| {
                let size = Vec2::new(image.size[0] as f32, image.size[1] as f32);
                if quad.filter != Filter::Sharp {
                    return image.sample(uv * size, [Vec2::ZERO, size], quad.filter);
                }
                let part = [quad.uv[0] * size, quad.uv[2] * size];
                let mut texel = image.sample(uv * size, part, Filter::Sharp);
                let enlarged = along.length() / (part[1].y - part[0].y);
                texel[3] = ((texel[3] - 0.5) * enlarged + 0.5).clamp(0.0, 1.0);
                texel
            });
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
