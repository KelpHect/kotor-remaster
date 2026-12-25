/// A decoded picture: brightness for every pixel, and two colours for every 2 x 2 pixels (YCbCr 4:2:0).
///
/// The samples are those of BT.601 with black at 16 and white at 235. The original shows them like
/// [`to_rgba`](Self::to_rgba) does.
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The game itself leaves this to a shader; the conversion is here for tests and tools.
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
