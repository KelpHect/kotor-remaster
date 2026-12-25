use ke_math::Vec2;

use crate::Extent;

/// The sizes the original can have. It draws its layouts at their own size there, in the middle of the display.
pub(crate) const ORIGINAL_SIZES: [[u32; 2]; 6] =
    [[640, 480], [800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]];

/// How tall the display is in units of the layouts when it doesn't have one of the original's sizes. A page of 480 covers
/// two thirds of it, and the scale is a whole number at 1440 and 2160 lines.
const HEIGHT: f32 = 720.0;

/// How the units of the layouts become pixels of the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
    /// How many pixels a unit is.
    pub scale: f32,
}

impl Fit {
    pub(crate) fn new(size: [u32; 2]) -> Self {
        let scale = if ORIGINAL_SIZES.contains(&size) { 1.0 } else { (size[1] as f32 / HEIGHT).max(1.0) };
        Self { size, scale }
    }

    /// The pixel of the display where the upper left corner of a panel lies, and its scale.
    ///
    /// Panels lie in the middle of the display, whatever the layout says (K1 0x0040a600, 0x0040aa00). One that doesn't fit
    /// the display is made smaller.
    pub(crate) fn center(&self, extent: Extent) -> (Vec2, f32) {
        let (corner, scale) = self.fill(extent);
        if scale <= self.scale { (corner, scale) } else { (self.corner(extent, self.scale), self.scale) }
    }

    /// The same for a panel that is made as large as the display allows.
    pub(crate) fn fill(&self, extent: Extent) -> (Vec2, f32) {
        let [width, height] = self.size.map(|side| side as f32);
        let scale = (width / extent.width.max(1) as f32).min(height / extent.height.max(1) as f32);
        (self.corner(extent, scale), scale)
    }

    fn corner(&self, extent: Extent, scale: f32) -> Vec2 {
        let display = Vec2::new(self.size[0] as f32, self.size[1] as f32);
        let free = (display - Vec2::new(extent.width as f32, extent.height as f32) * scale) / 2.0;
        Vec2::new(free.x.floor(), free.y.floor())
    }
}
