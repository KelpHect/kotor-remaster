use ke_frame::{Blend, Filter, ImageId};

/// A picture the interface can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    /// Its number in the drawing list.
    pub id: ImageId,
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// How the settings of the texture say it is mixed with what is there.
    pub blend: Blend,
    /// How the settings of the texture want it read. Those of the fonts take the nearest pixel.
    pub filter: Filter,
}

impl Image {
    pub(crate) fn width(&self) -> i32 {
        self.size[0] as i32
    }

    pub(crate) fn height(&self) -> i32 {
        self.size[1] as i32
    }
}
