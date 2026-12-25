use ke_math::Vec2;

use crate::Extent;

/// The sizes the original can have. It draws its layouts at their own size there, in the middle of the display.
const ORIGINAL_SIZES: [[u32; 2]; 6] = [[640, 480], [800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]];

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

/// Where a panel lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Placement {
    /// In the middle of the display (K1 0x0040a600, 0x0040aa00).
    #[default]
    Center,
}

impl Fit {
    pub(crate) fn new(size: [u32; 2]) -> Self {
        let scale = if ORIGINAL_SIZES.contains(&size) { 1.0 } else { (size[1] as f32 / HEIGHT).max(1.0) };
        Self { size, scale }
    }

    /// The scale for a panel, and the pixel of the display where its upper left corner lies. A panel that doesn't fit the
    /// display is made smaller.
    pub(crate) fn place(&self, extent: Extent, placement: Placement) -> (Vec2, f32) {
        let [width, height] = self.size.map(|side| side as f32);
        let room = (width / extent.width.max(1) as f32).min(height / extent.height.max(1) as f32);
        let scale = self.scale.min(room);
        let place = Vec2::new(extent.left as f32, extent.top as f32) * scale;
        let origin = match placement {
            Placement::Center => {
                let size = Vec2::new(extent.width as f32, extent.height as f32) * scale;
                let free = (Vec2::new(width, height) - size) / 2.0;
                Vec2::new(free.x.floor(), free.y.floor()) + place
            }
        };
        (origin, scale)
    }
}
