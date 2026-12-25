use super::bits::Bits;
use super::header::Header;
use super::tables::{LONG_BANDS, SHORT_BANDS};
use crate::file::Channels;

/// What a frame says about its granules before their samples.
#[derive(Clone, Copy, Debug)]
pub(super) struct Side {
    /// How many bytes before this frame its samples begin. They fill up the room that earlier frames left.
    pub before: usize,
    /// By granule and channel. Those the frame doesn't have stay empty.
    pub granules: [[Granule; 2]; 2],
}

/// How 576 samples of one channel are stored.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Granule {
    /// How many bits its scale factors and values take.
    pub bits: usize,
    /// How many pairs of values are stored one by one. After them come values of at most 1, in fours.
    pub pairs: usize,
    pub gain: u8,
    /// How many bits the scale factors have, packed.
    pub scale_code: u16,
    pub shape: Shape,
    /// Whether the lowest part of the spectrum is an ordinary long block, whatever the shape of the rest.
    pub mixed: bool,
    /// Taken from the gain of each window of a short block, in steps of 6 dB.
    pub window_cuts: [u8; 3],
    /// The code book of each region of pairs.
    pub books: [u8; 3],
    /// How many bands the first two regions have.
    pub regions: [usize; 2],
    /// Whether the upper bands are raised.
    pub treble: bool,
    /// Whether the steps of the scale factors are twice as large.
    pub coarse: bool,
    /// The code book of the values in fours.
    pub quads: bool,
    /// Which groups of scale factors are those of the granule before, from bit 3 on.
    pub shared: u8,
}

/// The window that a block is seen through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shape {
    #[default]
    Long,
    /// Goes over from long blocks to short ones.
    Start,
    /// Three short blocks, for sudden sounds.
    Short,
    /// Goes back to long blocks.
    Stop,
}

impl Side {
    /// `None` when the numbers can't be right.
    pub fn read(header: Header, bytes: &[u8]) -> Option<Self> {
        let mut bits = Bits::new(bytes);
        let mono = header.channels() == Channels::Mono;
        let mut shared = [0; 2];
        let before;
        if header.is_mpeg1() {
            before = bits.take(9) as usize;
            bits.skip(if mono { 5 } else { 3 });
            for shared in &mut shared[..header.channels().count()] {
                *shared = bits.take(4) as u8;
            }
        } else {
            before = bits.take(8) as usize;
            bits.skip(if mono { 1 } else { 2 });
        }
        let mut granules = [[Granule::default(); 2]; 2];
        for (index, granule) in granules[..header.granules()].iter_mut().enumerate() {
            for (channel, shared) in granule[..header.channels().count()].iter_mut().zip(shared) {
                *channel = Granule::read(header, &mut bits)?;
                if index == 1 && channel.shape != Shape::Short {
                    channel.shared = shared;
                }
            }
        }
        Some(Self { before, granules })
    }

    /// Whether all bits are there: with `old` bytes from earlier frames, and `new` ones in this frame.
    pub fn fits(&self, old: usize, new: usize) -> bool {
        let bits: usize = self.granules.iter().flatten().map(|granule| granule.bits).sum();
        self.before <= old && bits <= 8 * (self.before + new)
    }
}

impl Granule {
    fn read(header: Header, bits: &mut Bits<'_>) -> Option<Self> {
        let mut this = Self {
            bits: bits.take(12) as usize,
            pairs: bits.take(9) as usize,
            gain: bits.take(8) as u8,
            scale_code: bits.take(if header.is_mpeg1() { 4 } else { 9 }) as u16,
            ..Self::default()
        };
        if bits.flag() {
            this.shape = match bits.take(2) {
                1 => Shape::Start,
                2 => Shape::Short,
                3 => Shape::Stop,
                _ => return None,
            };
            this.mixed = bits.flag();
            this.books = [bits.take(5) as u8, bits.take(5) as u8, 0];
            this.window_cuts = std::array::from_fn(|_| bits.take(3) as u8);
            // The second region takes all that is left.
            this.regions = [if this.shape == Shape::Short && !this.mixed { 9 } else { 8 }, usize::MAX];
        } else {
            this.books = std::array::from_fn(|_| bits.take(5) as u8);
            this.regions = [bits.take(4) as usize + 1, bits.take(3) as usize + 1];
        }
        this.treble = if header.is_mpeg1() { bits.flag() } else { this.scale_code >= 500 };
        this.coarse = bits.flag();
        this.quads = bits.flag();
        // The standard doesn't say how the bands of a mixed block are divided at 8 kHz, the second row of the tables.
        (this.pairs <= 288 && !(this.mixed && header.bands() == 1)).then_some(this)
    }
}

/// How the lines of the spectrum are divided into bands with a scale factor each. For short blocks every band is there
/// three times in a row, once for each window.
#[derive(Clone, Debug)]
pub(super) struct Bands {
    widths: [u8; 39],
    /// How many bands belong to a long block. They come first.
    pub long: usize,
    count: usize,
}

impl Bands {
    pub fn new(header: Header, granule: &Granule) -> Self {
        let row = header.bands();
        let (long, skipped) = match (granule.shape, granule.mixed) {
            (Shape::Short, false) => (0, 0),
            // The long bands cover as many lines as the first three short ones.
            (Shape::Short, true) => (if header.is_mpeg1() { 8 } else { 6 }, 3),
            _ => (22, 13),
        };
        let mut widths = [0; 39];
        widths[..long].copy_from_slice(&LONG_BANDS[row][..long]);
        let short = &SHORT_BANDS[row][skipped..];
        for (three, width) in widths[long..].as_chunks_mut::<3>().0.iter_mut().zip(short) {
            three.fill(*width);
        }
        Self { widths, long, count: long + 3 * short.len() }
    }

    /// How many lines each band has.
    pub fn widths(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.widths[..self.count].iter().map(|width| usize::from(*width))
    }

    pub fn count(&self) -> usize {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_cover_the_spectrum_in_every_shape() {
        // Every version and sample rate that has a row in the tables.
        for kind in [0xfb, 0xf3, 0xe3] {
            for rate in 0..3 {
                let header = Header::read(&[0xff, kind, 0x50 | rate << 2, 0xc0]).expect("a header");
                for (shape, mixed) in [(Shape::Long, false), (Shape::Short, false), (Shape::Short, true)] {
                    if mixed && header.rate() == 8000 {
                        continue;
                    }
                    let bands = Bands::new(header, &Granule { shape, mixed, ..Granule::default() });
                    assert_eq!(bands.widths().sum::<usize>(), 576, "{} Hz, {shape:?}, {mixed}", header.rate());
                    assert!(bands.widths().all(|width| width % 2 == 0));
                }
            }
        }
    }
}
