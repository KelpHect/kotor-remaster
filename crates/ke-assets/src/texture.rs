use ke_formats::Txi;
use ke_reflect::Reflect;

/// A picture as the graphics card takes it, and how it is used.
///
/// The bytes are the asset's [data](crate::Assets::take_data): every level of the first layer from large to small, then the
/// next layer. Rows are in the order of the texture coordinate V, the first one at V = 0.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Texture {
    /// How a pixel is stored.
    pub format: TextureFormat,
    /// The width of the first level in pixels.
    pub width: u32,
    /// The height of the first level.
    pub height: u32,
    /// How many layers there are, and what they are.
    pub arrangement: Arrangement,
    /// Where each level lies in its layer.
    pub levels: Vec<Level>,
    /// How far apart the layers lie in the data, in bytes.
    pub layer_bytes: u32,
    /// The mean of alpha, from 0 to 1. The original decides by it which pixels are too transparent to draw.
    pub alpha_mean: f32,
    /// How the texture is used. When `is_bump_map` is set, red, green and blue are a direction from -1 to 1 and alpha says
    /// how well the directions agree that were merged into the pixel.
    pub settings: Txi,
}

/// How a texture stores pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum TextureFormat {
    /// One byte: how bright. Red, green and blue are the same, and alpha is 1.
    Gray8,
    /// Red, green, blue and alpha, a byte each.
    Rgba8,
    /// Blocks of 4 by 4 pixels in 8 bytes, without alpha: what Direct3D reads as transparent is black.
    Bc1,
    /// Blocks of 4 by 4 pixels in 16 bytes, with alpha.
    Bc3,
    /// The same, with finer colours. Pictures of our own models have them.
    Bc7,
}

/// Which pictures a texture has. Each is a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum Arrangement {
    /// One.
    Single,
    /// The six sides of a cube, in the order of Direct3D: +X, -X, +Y, -Y, +Z, -Z. The files of the games have them so already
    /// (K1 0x00424230); the original only swaps and turns those of a picture that nobody has prepared (0x00423f90).
    Cube,
    /// The pictures of an animation, in the order they are shown.
    Frames {
        /// How many.
        count: u32,
    },
}

/// One size of a picture.
///
/// Its place and the distance of its rows are such that Direct3D copies it from a buffer as it is, when the data starts at a
/// multiple of [`Level::ALIGN`] there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Level {
    /// Where it starts in its layer, a multiple of 512.
    pub offset: u32,
    /// How far apart its rows are in bytes, a multiple of 256. A row of blocks counts as one.
    pub row_pitch: u32,
    /// How many rows it has.
    pub rows: u32,
}

impl TextureFormat {
    /// The size of a pixel or, in formats with blocks, of a block in bytes.
    pub const fn block_bytes(self) -> u32 {
        match self {
            Self::Gray8 => 1,
            Self::Rgba8 => 4,
            Self::Bc1 => 8,
            Self::Bc3 | Self::Bc7 => 16,
        }
    }

    /// How many pixels a side of a block has: 4, or 1 in formats without blocks.
    pub const fn block_side(self) -> u32 {
        match self {
            Self::Gray8 | Self::Rgba8 => 1,
            Self::Bc1 | Self::Bc3 | Self::Bc7 => 4,
        }
    }
}

impl Arrangement {
    /// How many layers there are.
    pub const fn count(self) -> u32 {
        match self {
            Self::Single => 1,
            Self::Cube => 6,
            Self::Frames { count } => count,
        }
    }
}

impl Level {
    /// Levels start at multiples of this in a buffer.
    pub const ALIGN: u32 = 512;
    /// Rows lie a multiple of this apart.
    pub const PITCH_ALIGN: u32 = 256;

    /// How many bytes it takes, from its first row to the end of its last.
    pub const fn bytes(self) -> u32 {
        self.row_pitch * self.rows
    }
}

impl Texture {
    /// The width and height of a level in pixels.
    pub fn level_size(&self, level: usize) -> [u32; 2] {
        [self.width, self.height].map(|side| (side >> level).max(1))
    }

    /// How many bytes the data has.
    pub fn data_bytes(&self) -> usize {
        self.layer_bytes as usize * self.arrangement.count() as usize
    }

    /// Where a level of a layer lies in the data.
    ///
    /// # Panics
    ///
    /// Panics when the texture has no such level.
    pub fn place(&self, layer: u32, level: usize) -> std::ops::Range<usize> {
        let place = self.levels[level];
        let start = layer as usize * self.layer_bytes as usize + place.offset as usize;
        start..start + place.bytes() as usize
    }

    /// The levels of a picture of this format and size, one after the other as a buffer needs them, and how many bytes they
    /// take together.
    pub(crate) fn lay_out(format: TextureFormat, width: u32, height: u32, levels: u32) -> (Vec<Level>, u32) {
        let mut end = 0;
        let side = format.block_side();
        let place = |level: u32| {
            let [columns, rows] = [width, height].map(|pixels| (pixels >> level).max(1).div_ceil(side));
            let row_pitch = (columns * format.block_bytes()).next_multiple_of(Level::PITCH_ALIGN);
            let place = Level { offset: end, row_pitch, rows };
            end = (end + place.bytes()).next_multiple_of(Level::ALIGN);
            place
        };
        ((0..levels).map(place).collect(), end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_lie_where_a_buffer_needs_them() {
        let (levels, bytes) = Texture::lay_out(TextureFormat::Bc1, 256, 128, 9);
        let places: Vec<_> = levels.iter().map(|level| (level.offset, level.row_pitch, level.rows)).collect();
        assert_eq!(places[..3], [(0, 512, 32), (16_384, 256, 16), (20_480, 256, 8)]);
        assert_eq!(places[8], (levels[7].offset + 512, 256, 1), "a level of one block takes a row of 256 bytes");
        assert_eq!(bytes, levels[8].offset + 512);
        assert!(levels.iter().all(|level| level.offset % 512 == 0 && level.row_pitch % 256 == 0));
        let (gray, bytes) = Texture::lay_out(TextureFormat::Gray8, 300, 2, 1);
        assert_eq!((gray[0].row_pitch, gray[0].rows, bytes), (512, 2, 1024));
    }
}
