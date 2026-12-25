use std::fmt;

/// A decoded picture: brightness for every pixel, and two colours for every 2 x 2 pixels (YCbCr 4:2:0).
///
/// The samples are those of BT.601 with black at 16 and white at 235. For a shader, with samples and colours from 0 to 255:
///
/// ```text
/// light = 1.1644 * (clamp(y, 16, 235) - 16)
/// red   = light + 1.5960 * (cr - 128)
/// green = light - 0.8130 * (cr - 128) - 0.3918 * (cb - 128)
/// blue  = light + 2.0172 * (cb - 128)
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Brightness.
    pub y: Plane,
    /// How much bluer than grey a pixel is.
    pub cb: Plane,
    /// How much redder than grey a pixel is.
    pub cr: Plane,
}

/// The samples of one kind in a picture, row after row.
#[derive(Clone, PartialEq, Eq)]
pub struct Plane {
    width: usize,
    height: usize,
    stride: usize,
    samples: Vec<u8>,
}

impl Picture {
    /// A picture whose samples are all 0.
    pub fn new(width: u32, height: u32) -> Self {
        let colour = || Plane::new(width.div_ceil(2) as usize, height.div_ceil(2) as usize);
        Self { y: Plane::new(width as usize, height as usize), cb: colour(), cr: colour() }
    }

    /// Red, green, blue and an opaque alpha for each pixel, as the original turns pictures into 32-bit colours: each part
    /// is rounded towards zero, and 2 x 2 pixels share a colour without a transition (tables 0x30019ff0, rows 0x30029180).
    /// Every value is the same as from `BinkCopyToBuffer`. The engine leaves this to a shader; the conversion is here for
    /// tests and tools.
    pub fn to_rgba(&self) -> Vec<u8> {
        /// The factors are in units of 1/32768.
        fn part(sample: i32, factor: i32) -> i32 {
            sample * factor / 32768
        }
        let mut rgba = Vec::with_capacity(self.y.width * self.y.height * 4);
        for (row, y) in self.y.rows().enumerate() {
            let (cb, cr) = (self.cb.row(row / 2), self.cr.row(row / 2));
            for (column, y) in y.iter().enumerate() {
                let y = part((i32::from(*y) - 16).clamp(0, 219), 38154);
                let cb = i32::from(cb[column / 2]) - 128;
                let cr = i32::from(cr[column / 2]) - 128;
                let [r, g, b] = [y + part(cr, 52299), y - part(cr, 26639) - part(cb, 12837), y + part(cb, 66101)]
                    .map(|part| part.clamp(0, 255) as u8);
                rgba.extend([r, g, b, 255]);
            }
        }
        rgba
    }
}

impl Plane {
    fn new(width: usize, height: usize) -> Self {
        // Blocks of 16 x 16 samples have to fit, wherever they start.
        let stride = width.next_multiple_of(16);
        Self { width, height, stride, samples: vec![0; stride * height.next_multiple_of(16)] }
    }

    /// How many samples a row has.
    pub fn width(&self) -> usize {
        self.width
    }

    /// How many rows there are.
    pub fn height(&self) -> usize {
        self.height
    }

    /// The samples of row `row`.
    ///
    /// # Panics
    ///
    /// When there is no such row.
    pub fn row(&self, row: usize) -> &[u8] {
        assert!(row < self.height, "row {row} of {}", self.height);
        &self.samples[row * self.stride..][..self.width]
    }

    /// All rows, from top to bottom.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        (0..self.height).map(|row| self.row(row))
    }

    /// How far a sample is from the one below it.
    pub(crate) fn stride(&self) -> usize {
        self.stride
    }

    /// The samples with those to the right of the picture and below it.
    pub(crate) fn samples(&self) -> &[u8] {
        &self.samples
    }

    /// See [`samples`](Self::samples).
    pub(crate) fn samples_mut(&mut self) -> &mut [u8] {
        &mut self.samples
    }
}

impl fmt::Debug for Plane {
    /// Leaves out the samples, which are up to millions.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plane").field("width", &self.width).field("height", &self.height).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Worked out by hand from the rule of the original's tables, which round every part towards zero. The last green, for
    /// example, is 190 for the light, 91 less for red and 26 more for blue.
    #[test]
    fn colours_are_those_of_the_original() {
        let mut picture = Picture::new(4, 2);
        for (at, [y, cb, cr]) in [(0, [16, 128, 128]), (2, [235, 128, 128])] {
            picture.y.samples_mut()[at..at + 2].fill(y);
            (picture.cb.samples_mut()[at / 2], picture.cr.samples_mut()[at / 2]) = (cb, cr);
        }
        // Below: brighter than white, and a strong colour that leaves the range.
        let below = picture.y.stride();
        picture.y.samples_mut()[below..below + 4].copy_from_slice(&[0, 255, 100, 180]);
        let row = |picture: &Picture, row: usize| {
            Vec::from_iter(picture.to_rgba()[16 * row..][..16].chunks(4).map(|rgba| [rgba[0], rgba[1], rgba[2]]))
        };
        assert_eq!(row(&picture, 0), [[0; 3], [0; 3], [254; 3], [254; 3]]);
        assert_eq!(row(&picture, 1), [[0; 3], [254; 3], [97; 3], [190; 3]]);
        (picture.cb.samples_mut()[1], picture.cr.samples_mut()[1]) = (60, 240);
        assert_eq!(row(&picture, 1)[2..], [[255, 32, 0], [255, 125, 53]]);
    }
}
