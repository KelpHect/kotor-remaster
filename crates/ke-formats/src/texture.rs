//! Textures: TPC, which nearly all textures are, TGA, and the games' own kind of DDS.

mod blocks;
mod png;
mod read;
#[cfg(test)]
mod tests;

use std::ops::Range;

use crate::Txi;

/// The pixels of a texture, as a graphics card takes them, and the settings that came with them.
///
/// Rows are in the order of the texture coordinate V: the first one lies at V = 0. In a picture for the interface that is
/// the bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// How a pixel is stored.
    pub format: PixelFormat,
    /// The width of one image. A multiple of 4 when the format has blocks.
    pub width: u32,
    /// The height of one image. A multiple of 4 when the format has blocks.
    pub height: u32,
    /// Which images there are.
    pub arrangement: Arrangement,
    /// How many sizes every image has, from the full one down, each half as large as the one before.
    pub levels: u32,
    /// The images one after the other, each with its levels from large to small, without gaps.
    pub data: Vec<u8>,
    /// The mean of alpha, from 0 to 1. The original decides by it which pixels are too transparent to draw.
    pub alpha_mean: f32,
    /// How the texture is used, which a TPC file says at its end. Textures of other files have a TXI file for it, which the
    /// original never looks for when it has a TPC file.
    pub settings: Option<Txi>,
}

/// How a texture stores pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// One byte: how bright.
    Gray8,
    /// Red, green, blue and alpha, a byte each.
    Rgba8,
    /// Blocks of 4 by 4 pixels in 8 bytes, without alpha: what Direct3D reads as transparent is black.
    Bc1,
    /// Blocks of 4 by 4 pixels in 16 bytes, with alpha.
    Bc3,
}

/// Which images a texture has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arrangement {
    /// One.
    Single,
    /// The six sides of a cube, in the order of Direct3D: +X, -X, +Y, -Y, +Z, -Z.
    Cube,
    /// The pictures of an animation, `columns` times `rows` of them.
    Frames {
        /// How many were side by side in the picture they were cut from.
        columns: u32,
        /// How many rows the picture had.
        rows: u32,
    },
}

impl PixelFormat {
    /// The size of an image in bytes. Sides of 0 count as 1.
    pub fn image_bytes(self, width: u32, height: u32) -> usize {
        let (width, height) = (width.max(1) as usize, height.max(1) as usize);
        let blocks = width.div_ceil(4) * height.div_ceil(4);
        match self {
            Self::Gray8 => width * height,
            Self::Rgba8 => width * height * 4,
            Self::Bc1 => blocks * 8,
            Self::Bc3 => blocks * 16,
        }
    }
}

impl Arrangement {
    /// How many images there are.
    pub fn count(self) -> u32 {
        match self {
            Self::Single => 1,
            Self::Cube => 6,
            Self::Frames { columns, rows } => columns * rows,
        }
    }
}

impl Texture {
    /// The width and height of a level.
    pub fn level_size(&self, level: u32) -> [u32; 2] {
        [self.width, self.height].map(|side| (side >> level).max(1))
    }

    /// One level of one image.
    ///
    /// # Panics
    ///
    /// Panics when the texture has no such image or level.
    pub fn level(&self, image: u32, level: u32) -> &[u8] {
        &self.data[self.place(image, level)]
    }

    /// One level of one image as red, green, blue and alpha, for tools and tests.
    ///
    /// # Panics
    ///
    /// Panics when the texture has no such image or level.
    pub fn decode(&self, image: u32, level: u32) -> Vec<[u8; 4]> {
        let [width, height] = self.level_size(level);
        blocks::decode(self.format, self.level(image, level), width as usize, height as usize)
    }

    fn place(&self, image: u32, level: u32) -> Range<usize> {
        assert!(
            image < self.arrangement.count() && level < self.levels,
            "image {image}, level {level} of {:?} with {} levels",
            self.arrangement,
            self.levels
        );
        let bytes = |level| {
            let [width, height] = self.level_size(level);
            self.format.image_bytes(width, height)
        };
        let start = image as usize * (0..self.levels).map(bytes).sum::<usize>() + (0..level).map(bytes).sum::<usize>();
        start..start + bytes(level)
    }
}

/// How many levels an image has down to a single pixel.
fn full_chain(width: u32, height: u32) -> u32 {
    width.max(height).max(1).ilog2() + 1
}
