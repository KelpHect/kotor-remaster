use ke_math::Vec2;

use crate::Extent;

/// The sizes the original can have. It draws its layouts at their own size there, in the middle of the display.
pub(crate) const ORIGINAL_SIZES: [[u32; 2]; 6] =
    [[640, 480], [800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]];

/// How tall the display is in units of the layouts when it doesn't have one of the original's sizes. A page of 480 covers
/// two thirds of it, and the scale is a whole number at 1440 and 2160 lines.
const HEIGHT: f32 = 720.0;

/// Where a screen lies on the display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// In the middle, whatever the layout says (K1 0x0040a600, 0x0040aa00).
    #[default]
    Middle,
    /// In the middle, as large as the display allows.
    Fill,
    /// All over the display. There is a layout for each of the original's sizes, with the size at the end of its name, such
    /// as `mipc210x7`. On other displays the controls stay at the edges they are near.
    Spread,
}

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

    /// Width and height of the display in units.
    pub(crate) fn units(&self) -> [i32; 2] {
        self.size.map(|side| (side as f32 / self.scale).round() as i32)
    }

    /// The pixel of the display where the upper left corner of a panel lies, and its scale. A panel that doesn't fit the
    /// display is made smaller.
    pub(crate) fn place(&self, placement: Placement, extent: Extent) -> (Vec2, f32) {
        if placement == Placement::Spread {
            return (Vec2::ZERO, self.scale);
        }
        let display = Vec2::new(self.size[0] as f32, self.size[1] as f32);
        let size = Vec2::new(extent.width.max(1) as f32, extent.height.max(1) as f32);
        let largest = (display.x / size.x).min(display.y / size.y);
        let scale = if placement == Placement::Fill { largest } else { self.scale.min(largest) };
        let free = (display - size * scale) / 2.0;
        (Vec2::new(free.x.floor(), free.y.floor()), scale)
    }
}

/// The end of the names of layouts that are made for one size of the display, and that size.
const MADE_FOR: [(&str, [i32; 2]); 5] = [
    ("8x6", [800, 600]),
    ("10x7", [1024, 768]),
    ("12x9", [1280, 960]),
    ("12x10", [1280, 1024]),
    ("16x12", [1600, 1200]),
];

/// The end of the names of the layouts that suit a display of so many units best, the best one first.
pub(crate) fn made_for([width, height]: [i32; 2]) -> impl Iterator<Item = &'static str> {
    let mut sizes = MADE_FOR;
    sizes.sort_by_key(|(_, size)| ((size[1] - height).abs(), (size[0] - width).abs()));
    sizes.into_iter().map(|(name, _)| name)
}

/// Moves something that lies at `place` and is `length` long to where it belongs when the display grows from `old` to
/// `new` in this direction.
///
/// It keeps its distance to the edge it is near. In the middle it stays in the middle, or grows when it takes much of the
/// room. That is how the layouts of both games for the different sizes differ, but for a few units.
pub(crate) fn spread(place: i32, length: i32, old: i32, new: i32) -> (i32, i32) {
    let (before, after) = (place, old - place - length);
    let more = new - old;
    if 3 * (before - after).abs() > before + after {
        (if before < after { place } else { place + more }, length)
    } else if 5 * length >= 2 * old {
        (place, length + more)
    } else {
        (place + more / 2, length)
    }
}
