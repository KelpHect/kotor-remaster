use super::{Arrangement, PixelFormat, Texture, full_chain};
use crate::{FormatError, Reader, ResType, Result, Txi};

const TPC_HEADER: usize = 128;

impl Texture {
    /// Reads a texture from a file of this type: TPC, TGA, DDS or PNG.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged, or isn't a texture.
    pub fn read(kind: ResType, bytes: &[u8]) -> Result<Self> {
        match kind {
            ResType::TPC => Self::read_tpc(bytes),
            ResType::TGA => Self::read_tga(bytes),
            ResType::DDS => Self::read_dds(bytes),
            ResType::PNG => Self::read_png(bytes),
            other => Err(FormatError { format: "texture", offset: 0, problem: format!("a {other} file").into() }),
        }
    }

    /// Reads a TPC file.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged.
    pub fn read_tpc(bytes: &[u8]) -> Result<Self> {
        let start = Reader::new("TPC", bytes);
        let mut header = start.clone();
        // How many bytes the first level takes when the pixels are compressed, otherwise 0.
        let compressed = header.u32()? as usize;
        let alpha_mean = header.f32()?;
        let [width, height] = [header.u16()?, header.u16()?].map(u32::from);
        let (encoding, levels) = (header.u8()?, u32::from(header.u8()?));
        let mut pixels = start.at(TPC_HEADER)?;
        if width == 0 || height == 0 {
            return Err(start.error(format!("a texture of {width} by {height} pixels")));
        }
        let format = match (encoding, compressed) {
            (1, 0) => PixelFormat::Gray8,
            (2 | 4, 0) => PixelFormat::Rgba8,
            (2, _) => PixelFormat::Bc1,
            (4, _) => PixelFormat::Bc3,
            _ => return Err(start.error(format!("pixels of kind {encoding}"))),
        };
        let cube = height / width == 6;
        let mut texture = Self {
            format,
            width,
            height: if cube { height / 6 } else { height },
            arrangement: if cube { Arrangement::Cube } else { Arrangement::Single },
            levels,
            data: Vec::new(),
            alpha_mean,
            settings: None,
        };
        if levels == 0 || levels > full_chain(texture.width, texture.height) {
            return Err(start.error(format!("{levels} levels for {width} by {height} pixels")));
        }
        let mut hidden = texture.levels_without_a_side();
        if compressed != 0 {
            // A single block of 8 bytes counts as 16.
            let whole = format.image_bytes(texture.width, texture.height).max(16);
            if compressed > whole {
                // The pictures of an animation lie one after the other, each with all its levels, and the size is that of
                // all of them.
                let mut text = start.at(TPC_HEADER.saturating_add(compressed))?;
                let frames = Txi::read(text.bytes(text.remaining())?).frames;
                let [columns, rows] = frames.map(|count| u32::try_from(count).unwrap_or(0));
                if columns == 0 || rows == 0 || columns > width || rows > height {
                    let [columns, rows] = frames;
                    return Err(start.error(format!("{columns} by {rows} pictures in {width} by {height} pixels")));
                }
                texture.arrangement = Arrangement::Frames { columns, rows };
                (texture.width, texture.height) = (width / columns, height / rows);
                texture.levels = full_chain(texture.width, texture.height);
                hidden = 0;
            } else if compressed < whole {
                return Err(start.error(format!("{compressed} bytes for {width} by {height} pixels")));
            }
        }
        for _ in 0..texture.arrangement.count() {
            for level in 0..texture.levels {
                let [width, height] = texture.level_size(level);
                if encoding == 2 && compressed == 0 {
                    let colors = pixels.bytes(width as usize * height as usize * 3)?;
                    texture
                        .data
                        .extend(colors.as_chunks().0.iter().flat_map(|[red, green, blue]| [*red, *green, *blue, 255]));
                    continue;
                }
                texture.data.extend_from_slice(pixels.bytes(format.image_bytes(width, height))?);
            }
        }
        let end = pixels.offset();
        texture.settings = Some(settings(pixels.bytes(pixels.remaining())?, &bytes[end - hidden.min(end)..end]));
        Ok(texture.with_whole_blocks())
    }

    /// Reads a TGA file: gray, colours, or colours with alpha. The colours may be packed into runs.
    ///
    /// Like the original, it takes the first row as the lowest one, whatever the file says.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged, or is of another kind. Palettes are.
    pub fn read_tga(bytes: &[u8]) -> Result<Self> {
        let start = Reader::new("TGA", bytes);
        let mut header = start.clone();
        let [name_length, _, kind] = header.array()?;
        header.u16()?;
        let (palette_count, palette_bits) = (header.u16()?, header.u8()?);
        header.u32()?;
        let [width, height] = [header.u16()?, header.u16()?].map(u32::from);
        let [depth, _] = header.array()?;
        header.bytes(usize::from(name_length) + usize::from(palette_count) * usize::from(palette_bits / 8))?;
        let (format, runs) = match (kind, depth) {
            (3, 8) => (PixelFormat::Gray8, false),
            (2, 24 | 32) => (PixelFormat::Rgba8, false),
            (10, 24 | 32) => (PixelFormat::Rgba8, true),
            _ => return Err(start.error(format!("pixels of kind {kind} with {depth} bits"))),
        };
        let count = width as usize * height as usize;
        if count == 0 {
            return Err(start.error(format!("a texture of {width} by {height} pixels")));
        }
        let bytes_each = usize::from(depth / 8);
        let color = |pixel: &[u8]| [pixel[2], pixel[1], pixel[0], pixel.get(3).copied().unwrap_or(255)];
        let data = if format == PixelFormat::Gray8 {
            header.bytes(count)?.to_vec()
        } else if runs {
            let mut data = Vec::new();
            while data.len() < count * 4 {
                let packet = header.u8()?;
                let length = usize::from(packet & 0x7f) + 1;
                if packet & 0x80 != 0 {
                    let pixel = color(header.bytes(bytes_each)?);
                    data.extend(std::iter::repeat_n(pixel, length).flatten());
                } else {
                    data.extend(header.bytes(length * bytes_each)?.chunks_exact(bytes_each).flat_map(color));
                }
            }
            data.truncate(count * 4);
            data
        } else {
            header.bytes(count * bytes_each)?.chunks_exact(bytes_each).flat_map(color).collect()
        };
        Ok(Self {
            alpha_mean: if depth == 32 { alpha_mean(&data) } else { 1.0 },
            format,
            width,
            height,
            arrangement: Arrangement::Single,
            levels: 1,
            data,
            settings: None,
        })
    }

    /// Reads a DDS file as the games have it, which isn't Microsoft's (K1 0x00710ee0). Neither game ships one.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged.
    pub fn read_dds(bytes: &[u8]) -> Result<Self> {
        let start = Reader::new("DDS", bytes);
        let mut pixels = start.clone();
        let (width, height) = (pixels.u32()?, pixels.u32()?);
        let [channels, ..] = pixels.array::<4>()?;
        pixels.u32()?;
        let alpha_mean = pixels.f32()?;
        let format = match channels {
            3 => PixelFormat::Bc1,
            4 => PixelFormat::Bc3,
            _ => return Err(start.error(format!("pixels with {channels} channels"))),
        };
        if width == 0 || height == 0 || width.max(height) > u32::from(u16::MAX) {
            return Err(start.error(format!("a texture of {width} by {height} pixels")));
        }
        let mut texture = Self {
            format,
            width,
            height,
            arrangement: Arrangement::Single,
            levels: 0,
            data: Vec::new(),
            alpha_mean,
            settings: None,
        };
        for level in 0..full_chain(width, height) {
            let [width, height] = texture.level_size(level);
            match pixels.bytes(format.image_bytes(width, height)) {
                Ok(level) => texture.data.extend_from_slice(level),
                // The levels end where the file does.
                Err(_) if level > 0 => break,
                Err(error) => return Err(error),
            }
            texture.levels += 1;
        }
        Ok(texture.with_whole_blocks())
    }

    /// How many bytes the levels take whose width or height, halved without a lower limit, is 0.
    fn levels_without_a_side(&self) -> usize {
        let small = (0..self.levels).filter(|level| self.width.min(self.height) >> level == 0);
        let bytes = |level| {
            let [width, height] = self.level_size(level);
            self.format.image_bytes(width, height)
        };
        self.arrangement.count() as usize * small.map(bytes).sum::<usize>()
    }

    /// Unpacks a texture whose sides aren't multiples of 4, because Direct3D takes blocks only as a whole.
    fn with_whole_blocks(mut self) -> Self {
        let blocks = matches!(self.format, PixelFormat::Bc1 | PixelFormat::Bc3);
        if !blocks || (self.width.is_multiple_of(4) && self.height.is_multiple_of(4)) {
            return self;
        }
        let images = 0..self.arrangement.count();
        let levels = images.flat_map(|image| (0..self.levels).map(move |level| (image, level)));
        self.data = levels.flat_map(|(image, level)| self.decode(image, level)).flatten().collect();
        self.format = PixelFormat::Rgba8;
        self
    }
}

/// The settings after the pixels, as the original finds them. `before` are the bytes in front of them that it reads too.
///
/// The original halves the sides of a level down to 0 instead of 1 when it counts the bytes of all levels (K1
/// 0x00712ff0, K2 0x00945f20). So in a texture that isn't square it takes the last levels for text, and the first line,
/// which begins with them, says nothing to it. In both games that is why grenades and stun batons don't shine.
fn settings(text: &[u8], before: &[u8]) -> Txi {
    let lost = !before.is_empty() && !before.ends_with(b"\n");
    let first_line = text.iter().position(|byte| *byte == b'\n').map_or(text.len(), |end| end + 1);
    Txi::read(&text[if lost { first_line } else { 0 }..])
}

pub(super) fn alpha_mean(pixels: &[u8]) -> f32 {
    let sum: u64 = pixels.iter().skip(3).step_by(4).map(|alpha| u64::from(*alpha)).sum();
    (sum as f64 / (pixels.len() / 4) as f64 / 255.0) as f32
}
