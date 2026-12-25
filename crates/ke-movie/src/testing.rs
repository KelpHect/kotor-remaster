//! Made-up movies for tests.

use crate::{FrameRate, Info};

/// Writes bits, the lowest of each byte first.
#[derive(Clone, Debug, Default)]
pub(crate) struct BitWriter {
    pub(crate) bytes: Vec<u8>,
    free: u32,
}

/// The values for the blocks of a plane, with those that stand between the blocks in `blocks`. All codes are plain.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlaneStream {
    pub(crate) types: Vec<u8>,
    pub(crate) double_types: Vec<u8>,
    pub(crate) colours: Vec<u8>,
    pub(crate) patterns: Vec<u8>,
    pub(crate) right: Vec<i8>,
    pub(crate) down: Vec<i8>,
    pub(crate) means: Vec<i16>,
    pub(crate) difference_means: Vec<i16>,
    pub(crate) runs: Vec<u8>,
    pub(crate) blocks: BitWriter,
}

/// What an entry in the list of coefficients stands for, starting with the coefficient of its number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    FourAndTree,
    TreeOf4,
    Four,
    One,
}

/// A made-up movie file.
#[derive(Clone, Debug)]
pub(crate) struct FileStream {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rate: (u32, u32),
    /// Samples per second, flags and number of each sound track.
    pub(crate) tracks: Vec<(u16, u16, u32)>,
    /// The frames: a packet for each track, and the picture.
    pub(crate) frames: Vec<(Vec<Vec<u8>>, Vec<u8>)>,
}

impl BitWriter {
    pub(crate) fn put(&mut self, value: u32, count: u32) {
        assert!(count == 32 || value < 1 << count, "{value} doesn't fit into {count} bits");
        for bit in 0..count {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            let last = self.bytes.last_mut().expect("a byte was pushed at the start");
            *last |= ((value >> bit & 1) as u8) << (8 - self.free);
            self.free -= 1;
        }
    }

    /// Appends the first `count` bits of `other`.
    fn append(&mut self, other: &Self, count: usize) {
        (0..count).for_each(|at| self.put((other.bytes[at / 8] >> (at % 8) & 1).into(), 1));
    }

    /// How many bits were written.
    fn count(&self) -> usize {
        self.bytes.len() * 8 - self.free as usize
    }

    /// Fills up the last 32-bit word.
    pub(crate) fn end_word(&mut self) {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.free = 0;
    }

    fn put_with_sign(&mut self, value: i32, count: u32) {
        self.put(value.unsigned_abs(), count);
        if value != 0 {
            self.put((value < 0).into(), 1);
        }
    }
}

/// The header of a silent movie with 25 frames per second.
pub(crate) fn info(width: u32, height: u32) -> Info {
    Info { width, height, frames: 1, rate: FrameRate { frames: 25, seconds: 1 }, audio: Vec::new() }
}

/// Numbers without a pattern, the same ones in every run.
pub(crate) fn noise(seed: u32) -> impl FnMut(u32) -> u32 {
    let mut state = seed;
    move |below| {
        state = (u64::from(state) * 48271 % 0x7fff_ffff) as u32;
        state % below
    }
}

/// Goes through the list of coefficients once, for the bit `round` of `values`. Calls `found` for every coefficient that
/// has no higher bit.
fn write_round(
    bits: &mut BitWriter,
    list: &mut Vec<(usize, Kind)>,
    values: &[i32; 64],
    round: u32,
    mut found: impl FnMut(&mut BitWriter, usize),
) {
    let is_due = |number: usize| values[number].unsigned_abs() >> round != 0;
    let mut late = Vec::new();
    let mut at = 0;
    while at < list.len() {
        let (first, kind) = list[at];
        let size = match kind {
            Kind::FourAndTree => 20,
            Kind::TreeOf4 => 16,
            Kind::Four => 4,
            Kind::One => 1,
        };
        let is_next = (first..first + size).any(is_due);
        bits.put(is_next.into(), 1);
        if !is_next {
            at += 1;
            continue;
        }
        match kind {
            Kind::TreeOf4 => {
                list[at].1 = Kind::Four;
                list.extend([4, 8, 12].map(|group| (first + group, Kind::Four)));
                continue;
            }
            Kind::FourAndTree => list[at] = (first + 4, Kind::TreeOf4),
            Kind::Four | Kind::One => {
                list.remove(at);
            }
        }
        if kind == Kind::One {
            found(bits, first);
            continue;
        }
        for number in first..first + 4 {
            bits.put((!is_due(number)).into(), 1);
            if is_due(number) { found(bits, number) } else { late.insert(0, (number, Kind::One)) }
        }
    }
    list.splice(0..0, late);
}

/// Writes all coefficients but the first, by their numbers in the stream, and the level of quality.
pub(crate) fn write_coefficients(bits: &mut BitWriter, values: &[i32; 64], level: u32) {
    let rounds = values[1..].iter().map(|value| 32 - value.unsigned_abs().leading_zeros()).max().unwrap_or_default();
    bits.put(rounds, 4);
    let mut list = vec![(4, Kind::FourAndTree), (24, Kind::FourAndTree), (44, Kind::FourAndTree)];
    list.extend([1, 2, 3].map(|number| (number, Kind::One)));
    for round in (0..rounds).rev() {
        write_round(bits, &mut list, values, round, |bits, number| {
            bits.put(values[number].unsigned_abs() & ((1 << round) - 1), round);
            bits.put((values[number] < 0).into(), 1);
        });
    }
    bits.put(level, 4);
}

/// Writes differences by their numbers in the stream. At least one has to be there, and at most 128 bits in all of them.
pub(crate) fn write_differences(bits: &mut BitWriter, values: &[i32; 64]) {
    let mut left: u32 = values.iter().map(|value| value.unsigned_abs().count_ones()).sum();
    let rounds = values.iter().map(|value| 32 - value.unsigned_abs().leading_zeros()).max().unwrap_or_default();
    bits.put(left - 1, 7);
    bits.put(rounds - 1, 3);
    let mut list = vec![(4, Kind::FourAndTree), (24, Kind::FourAndTree), (44, Kind::FourAndTree), (0, Kind::Four)];
    let mut known: Vec<usize> = Vec::new();
    let mut all = BitWriter::default();
    // Nothing is written behind the last correction.
    let mut end = 0;
    for round in (0..rounds).rev() {
        for number in &known {
            let bit = values[*number].unsigned_abs() >> round & 1;
            all.put(bit, 1);
            left -= bit;
            if left == 0 && end == 0 {
                end = all.count();
            }
        }
        write_round(&mut all, &mut list, values, round, |all, number| {
            known.push(number);
            all.put((values[number] < 0).into(), 1);
            left -= 1;
            if left == 0 && end == 0 {
                end = all.count();
            }
        });
    }
    bits.append(&all, end);
}

impl PlaneStream {
    /// The bytes of a plane that is `columns` blocks wide.
    ///
    /// The first row gets the values of all rows, and one more of each kind, so that no row asks for another chunk.
    pub(crate) fn finish(&self, columns: u32) -> Vec<u8> {
        let mut bits = BitWriter::default();
        // The first of the 16 codes writes every value as it is.
        for _ in 0..23 {
            bits.put(0, 4);
        }
        let size = |bits: &mut BitWriter, most: u32, count: usize| bits.put(count as u32 + 1, (most + 511).ilog2() + 1);
        for (values, most) in [(&self.types, columns), (&self.double_types, columns / 2)] {
            size(&mut bits, most, values.len());
            bits.put(0, 1);
            values.iter().chain([&0]).for_each(|value| bits.put((*value).into(), 4));
        }
        size(&mut bits, columns * 64, self.colours.len());
        bits.put(0, 1);
        for colour in self.colours.iter().chain([&0]) {
            bits.put((colour >> 4).into(), 4);
            bits.put((colour & 15).into(), 4);
        }
        size(&mut bits, columns * 8, self.patterns.len());
        self.patterns.iter().chain([&0]).for_each(|pattern| bits.put((*pattern).into(), 8));
        for distances in [&self.right, &self.down] {
            size(&mut bits, columns, distances.len());
            bits.put(0, 1);
            distances.iter().chain([&0]).for_each(|distance| bits.put_with_sign((*distance).into(), 4));
        }
        for (means, signed) in [(&self.means, false), (&self.difference_means, true)] {
            size(&mut bits, columns, means.len());
            let first: i32 = means.first().copied().unwrap_or_default().into();
            if signed {
                bits.put_with_sign(first, 10)
            } else {
                bits.put(first as u32, 11)
            }
            // The first of the list was written; the one too many at the end is equal to the last.
            let steps: Vec<i32> = means.windows(2).map(|pair| i32::from(pair[1]) - i32::from(pair[0])).collect();
            let extra = usize::from(!means.is_empty());
            for steps in [steps, vec![0; extra]].concat().chunks(8) {
                bits.put(12, 4);
                steps.iter().for_each(|step| bits.put_with_sign(*step, 12));
            }
        }
        size(&mut bits, columns * 48, self.runs.len());
        bits.put(0, 1);
        self.runs.iter().chain([&0]).for_each(|run| bits.put((*run).into(), 4));
        bits.append(&self.blocks, self.blocks.count());
        bits.end_word();
        bits.bytes
    }
}

/// A picture of its three planes in the order of the stream: brightness, red, blue.
pub(crate) fn picture(planes: [&[u8]; 3]) -> Vec<u8> {
    let size = 4 + planes[0].len() as u32;
    [&size.to_le_bytes(), planes[0], planes[1], planes[2]].concat()
}

/// A plane of blocks that are all `colour`.
pub(crate) fn plain_plane(columns: u32, rows: u32, colour: u8) -> Vec<u8> {
    plane_of(columns, &vec![colour; (columns * rows) as usize])
}

/// A plane of blocks that each have one colour.
fn plane_of(columns: u32, colours: &[u8]) -> Vec<u8> {
    PlaneStream { types: vec![6; colours.len()], colours: colours.to_vec(), ..PlaneStream::default() }.finish(columns)
}

/// A silent movie of one frame, made of blocks that each have one colour. `y` has the brightness of the blocks of 8 x 8
/// pixels, `columns` of them in a row, and `cb` and `cr` the colours of those of 16 x 16 pixels.
///
/// # Panics
///
/// Panics when the blocks don't make up a whole picture.
pub fn still(columns: u32, y: &[u8], [cb, cr]: [&[u8]; 2]) -> Vec<u8> {
    let count = columns.div_ceil(2) as usize * y.len().div_ceil(2 * columns as usize);
    assert!(y.len().is_multiple_of(columns as usize) && [cb, cr].iter().all(|plane| plane.len() == count));
    let planes = [plane_of(columns, y), plane_of(columns.div_ceil(2), cr), plane_of(columns.div_ceil(2), cb)];
    FileStream {
        width: 8 * columns,
        height: 8 * (y.len() as u32 / columns),
        rate: (25, 1),
        tracks: Vec::new(),
        frames: vec![(Vec::new(), picture([&planes[0], &planes[1], &planes[2]]))],
    }
    .finish()
}

/// A movie of 32 x 16 pixels with 25 frames a second. Every frame has another brightness, and a block of 480 samples whose
/// level is another one too.
pub fn movie(frames: u32) -> Vec<u8> {
    let frame = |number: u32| {
        let mut sound = BitWriter::default();
        // The first coefficient is the level. Its exponent makes a quarter of the full volume out of the highest level.
        let level = [(480 * 2, 32), (0, 2), (17, 5), (number * 60_013 % (1 << 23), 23), (number % 2, 1)];
        level.iter().for_each(|(value, count)| sound.put(*value, *count));
        sound.bytes.resize(100, 0);
        let [y, colour] = [plain_plane(4, 2, (number * 7) as u8), plain_plane(2, 1, 128)];
        (vec![sound.bytes], picture([&y, &colour, &colour]))
    };
    FileStream {
        width: 32,
        height: 16,
        rate: (25, 1),
        tracks: vec![(11025, 0x5000, 0)],
        frames: (0..frames).map(frame).collect(),
    }
    .finish()
}

impl FileStream {
    pub(crate) fn finish(&self) -> Vec<u8> {
        let frames: Vec<Vec<u8>> = self
            .frames
            .iter()
            .map(|(sound, picture)| {
                let sound =
                    sound.iter().flat_map(|packet| [&(packet.len() as u32).to_le_bytes(), packet.as_slice()].concat());
                sound.chain(picture.iter().copied()).collect()
            })
            .collect();
        let start = 44 + 12 * self.tracks.len() + 4 * (frames.len() + 1);
        let largest = frames.iter().map(Vec::len).max().unwrap_or_default();
        let length = start + frames.iter().map(Vec::len).sum::<usize>();
        let count = frames.len() as u32;
        let mut file = b"BIKi".to_vec();
        let tracks = self.tracks.len() as u32;
        let header =
            [length as u32 - 8, count, largest as u32, count, self.width, self.height, self.rate.0, self.rate.1];
        file.extend(header.into_iter().chain([0, tracks]).flat_map(u32::to_le_bytes));
        file.extend(self.tracks.iter().flat_map(|_| 65536_u32.to_le_bytes()));
        file.extend(self.tracks.iter().flat_map(|(rate, flags, _)| [rate.to_le_bytes(), flags.to_le_bytes()].concat()));
        file.extend(self.tracks.iter().flat_map(|(_, _, id)| id.to_le_bytes()));
        let mut place = start as u32;
        for (number, frame) in frames.iter().enumerate() {
            assert!(place.is_multiple_of(2), "frame {number} starts at {place}, whose lowest bit has another meaning");
            file.extend((place | u32::from(number == 0)).to_le_bytes());
            place += frame.len() as u32;
        }
        file.extend(place.to_le_bytes());
        file.extend(frames.concat());
        file
    }
}
