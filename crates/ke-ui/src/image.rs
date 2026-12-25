use ke_frame::{Blend, ImageId};

/// A picture the interface can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    /// Its number in the drawing list.
    pub id: ImageId,
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// How the settings of the texture say it is mixed with what is there.
    pub blend: Blend,
    /// Whether the settings of the texture leave it smooth between its pixels. Those of the fonts don't.
    pub is_smooth: bool,
}

impl Image {
    pub(crate) fn width(&self) -> i32 {
        self.size[0] as i32
    }

    pub(crate) fn height(&self) -> i32 {
        self.size[1] as i32
    }
}
