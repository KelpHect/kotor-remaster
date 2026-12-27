use ke_gpu::{ShaderData, Texture};

/// Width and height of a picture in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Extent {
    /// Pixels from left to right.
    pub width: u32,
    /// Pixels from top to bottom.
    pub height: u32,
}

/// The two sizes of a frame. The scene may be drawn smaller than it is shown, and that may change with every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameSize {
    /// What the scene is drawn at.
    pub drawing: Extent,
    /// What the display shows.
    pub display: Extent,
}

/// Size, mip levels and layers of a texture. An [`Extent`] alone means one of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    /// The size of the largest mip level.
    pub size: Extent,
    /// Mip levels.
    pub mips: u16,
    /// Array slices; 6 for a cube.
    pub layers: u16,
    /// Read as a cube map.
    pub cube: bool,
    /// How many places in each pixel are drawn: see [`TextureDesc::samples`](ke_gpu::TextureDesc::samples).
    pub samples: u8,
}

impl Extent {
    /// A width and a height.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// A fraction of the size, rounded up: 1080 lines divided by 16 are 68.
    pub const fn divided_by(self, divisor: u32) -> Self {
        Self { width: self.width.div_ceil(divisor), height: self.height.div_ceil(divisor) }
    }

    /// How many thread groups of `side` by `side` pixels cover the picture, for a dispatch.
    pub const fn groups(self, side: u32) -> [u32; 3] {
        [self.width.div_ceil(side), self.height.div_ceil(side), 1]
    }
}

impl From<[u32; 2]> for Extent {
    fn from([width, height]: [u32; 2]) -> Self {
        Self { width, height }
    }
}

impl From<Extent> for FrameSize {
    fn from(size: Extent) -> Self {
        Self { drawing: size, display: size }
    }
}

impl From<Extent> for Shape {
    fn from(size: Extent) -> Self {
        Self { size, mips: 1, layers: 1, cube: false, samples: 1 }
    }
}

impl From<&Texture> for Shape {
    fn from(texture: &Texture) -> Self {
        Self {
            size: Extent::new(texture.width(), texture.height()),
            mips: texture.mips(),
            layers: texture.layers(),
            cube: texture.is_cube(),
            samples: texture.samples(),
        }
    }
}

/// `uint2`.
impl ShaderData for Extent {
    const SIZE: usize = 8;

    fn write(&self, bytes: &mut [u8]) {
        [self.width, self.height].write(bytes);
    }
}
