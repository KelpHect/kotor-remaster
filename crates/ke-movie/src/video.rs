use ke_formats::FormatError;

use crate::bits::Bits;
use crate::block::{Search, fill_along_path};
use crate::bundle::{Bundle, ColourTrees, FirstMean};
use crate::error::Damage;
use crate::picture::{Picture, Plane};
use crate::tables::{INTER_SCALES, INTRA_SCALES, PATHS};
use crate::transform::transform;
use crate::tree::Tree;
use crate::{Info, Result};

/// The block types (0x3001d3b0).
mod kind {
    /// The same place in the picture before.
    pub(super) const SAME: u8 = 0;
    /// A block of 16 x 16 pixels, which is one of the types from [`PATH`] on in double size.
    pub(super) const DOUBLE: u8 = 1;
    /// A place nearby in the picture before.
    pub(super) const MOVED: u8 = 2;
    /// Runs of colours along a path through the block.
    pub(super) const PATH: u8 = 3;
    /// A place nearby, and a few differences.
    pub(super) const MOVED_WITH_DIFFERENCES: u8 = 4;
    /// A cosine transform.
    pub(super) const TRANSFORM: u8 = 5;
    /// A single colour.
    pub(super) const COLOUR: u8 = 6;
    /// A place nearby, and a cosine transform of the difference.
    pub(super) const MOVED_WITH_TRANSFORM: u8 = 7;
    /// Two colours, and a bit for each pixel.
    pub(super) const PATTERN: u8 = 8;
    /// 64 colours.
    pub(super) const RAW: u8 = 9;
}

/// Decodes the pictures of a movie, one after the other. Doesn't allocate after the start.
#[derive(Debug)]
pub struct VideoDecoder {
    types: Bundle<u8>,
    double_types: Bundle<u8>,
    colours: Bundle<u8>,
    patterns: Bundle<u8>,
    right: Bundle<i8>,
    down: Bundle<i8>,
    means: Bundle<i16>,
    difference_means: Bundle<i16>,
    runs: Bundle<u8>,
    search: Search,
}

/// The codes of a plane.
struct Trees {
    types: Tree,
    double_types: Tree,
    colours: ColourTrees,
    patterns: Tree,
    right: Tree,
    down: Tree,
    runs: Tree,
}

impl VideoDecoder {
    /// Prepares for the pictures of a movie.
    pub fn new(info: &Info) -> Self {
        let blocks = info.width.div_ceil(8) as usize;
        Self {
            types: Bundle::new(blocks),
            double_types: Bundle::new(blocks / 2),
            colours: Bundle::new(blocks * 64),
            patterns: Bundle::new(blocks * 8),
            right: Bundle::new(blocks),
            down: Bundle::new(blocks),
            means: Bundle::new(blocks),
            difference_means: Bundle::new(blocks),
            runs: Bundle::new(blocks * 48),
            search: Search::new(),
        }
    }

    /// Decodes the picture in `packet`. Most pictures are made from the one before, `previous`.
    ///
    /// # Errors
    ///
    /// Fails when the packet is damaged. `picture` then holds what was decoded up to there.
    ///
    /// # Panics
    ///
    /// When one of the pictures doesn't have the size of the movie's.
    pub fn decode(&mut self, packet: &[u8], previous: &Picture, picture: &mut Picture) -> Result<()> {
        // The size of the first plane comes first and counts itself.
        let error = |offset, problem: Damage| FormatError { format: "BIK picture", offset, problem: problem.into() };
        let size = packet.first_chunk().map_or(0, |size| u32::from_le_bytes(*size) as usize);
        let Some(first) = packet.get(4..size) else {
            return Err(error(0, "the first plane doesn't fit into the picture").into());
        };
        self.decode_plane(first, &previous.y, &mut picture.y)
            .map_err(|(offset, problem)| error(4 + offset, problem))?;
        // The colours follow, red before blue.
        let mut start = size;
        for (previous, plane) in [(&previous.cr, &mut picture.cr), (&previous.cb, &mut picture.cb)] {
            let rest = packet.get(start..).unwrap_or_default();
            let used = self.decode_plane(rest, previous, plane);
            start += used.map_err(|(offset, problem)| error(start + offset, problem))?;
        }
        Ok(())
    }

    /// Decodes a plane from the start of `bytes` and returns how many of them it took, or where it failed and why.
    fn decode_plane(
        &mut self,
        bytes: &[u8],
        previous: &Plane,
        plane: &mut Plane,
    ) -> std::result::Result<usize, (usize, Damage)> {
        let mut bits = Bits::new(bytes);
        match self.decode_blocks(&mut bits, previous, plane) {
            Ok(()) => Ok(bits.next_word()),
            Err(problem) => Err((bits.position() / 8, problem)),
        }
    }

    fn decode_blocks(
        &mut self,
        bits: &mut Bits<'_>,
        previous: &Plane,
        plane: &mut Plane,
    ) -> std::result::Result<(), Damage> {
        let (columns, rows) = (plane.width().div_ceil(8), plane.height().div_ceil(8));
        let stride = plane.stride();
        let mut trees = self.start_plane(columns, bits);
        let mut copied = 0;
        for row in 0..rows {
            self.fill_bundles(&mut trees, bits)?;
            if row % 2 == 0 {
                // Most blocks stay as they are. The others are drawn over them, and blocks of double size reach into the
                // next row. Moved blocks come from up to 15 lines below, so the copy runs ahead to have those in the cache.
                let end = (8 * (row + 4) * stride).min(plane.samples().len());
                plane.samples_mut()[copied..end].copy_from_slice(&previous.samples()[copied..end]);
                copied = end;
            }
            let mut column = 0;
            while column < columns {
                let at = (row * stride + column) * 8;
                let kind = self.types.take()?;
                if kind == kind::DOUBLE {
                    // The lower half of the blocks was drawn with the row above.
                    if row % 2 == 0 {
                        let kind = self.double_types.take()?;
                        let block = self.new_block(kind, bits)?;
                        put_double(&block, plane, at);
                    }
                    column += 2;
                    continue;
                }
                if kind == kind::SAME {
                    column += 1;
                    continue;
                }
                let block = match kind {
                    kind::MOVED | kind::MOVED_WITH_DIFFERENCES | kind::MOVED_WITH_TRANSFORM => {
                        let (right, down) = (isize::from(self.right.take()?), isize::from(self.down.take()?));
                        let from = at.wrapping_add_signed(down * stride as isize + right);
                        let mut block = block_at(previous, from)?;
                        if kind == kind::MOVED_WITH_DIFFERENCES {
                            for (sample, difference) in block.iter_mut().zip(self.search.differences(bits)) {
                                *sample = sample.wrapping_add_signed(difference);
                            }
                        } else if kind == kind::MOVED_WITH_TRANSFORM {
                            let mean = self.difference_means.take()?;
                            let differences = transform(&self.search.coefficients(bits, mean, &INTER_SCALES));
                            for (sample, difference) in block.iter_mut().zip(differences) {
                                *sample = sample.wrapping_add(difference);
                            }
                        }
                        block
                    }
                    kind => self.new_block(kind, bits)?,
                };
                put(&block, plane, at);
                column += 1;
            }
            if bits.is_past_end() {
                return Err("the picture is cut off");
            }
        }
        Ok(())
    }

    /// Decodes a block that isn't made from the picture before.
    fn new_block(&mut self, kind: u8, bits: &mut Bits<'_>) -> std::result::Result<[u8; 64], Damage> {
        match kind {
            kind::PATH => {
                let path = &PATHS[bits.read(4) as usize % 16];
                fill_along_path(bits, path, &mut self.runs, &mut self.colours)
            }
            kind::TRANSFORM => Ok(transform(&self.search.coefficients(bits, self.means.take()?, &INTRA_SCALES))),
            kind::COLOUR => Ok([self.colours.take()?; 64]),
            kind::PATTERN => {
                let colours = [self.colours.take()?, self.colours.take()?];
                let mut block = [0; 64];
                for (pixels, pattern) in block.as_chunks_mut::<8>().0.iter_mut().zip(self.patterns.take_many(8)?) {
                    for (bit, pixel) in pixels.iter_mut().enumerate() {
                        *pixel = colours[usize::from(pattern >> bit & 1)];
                    }
                }
                Ok(block)
            }
            kind::RAW => {
                let mut block = [0; 64];
                block.copy_from_slice(self.colours.take_many(64)?);
                Ok(block)
            }
            _ => Err("there is no such block type"),
        }
    }

    /// Reads the codes of a plane that is `columns` blocks wide.
    fn start_plane(&mut self, columns: usize, bits: &mut Bits<'_>) -> Trees {
        self.types.start(columns);
        self.double_types.start(columns / 2);
        self.colours.start(columns * 64);
        self.patterns.start(columns * 8);
        self.right.start(columns);
        self.down.start(columns);
        self.means.start(columns);
        self.difference_means.start(columns);
        self.runs.start(columns * 48);
        Trees {
            types: Tree::read(bits),
            double_types: Tree::read(bits),
            colours: ColourTrees::read(bits),
            patterns: Tree::read(bits),
            right: Tree::read(bits),
            down: Tree::read(bits),
            runs: Tree::read(bits),
        }
    }

    /// Gives every bundle that is used up its next chunk.
    fn fill_bundles(&mut self, trees: &mut Trees, bits: &mut Bits<'_>) -> std::result::Result<(), Damage> {
        self.types.fill_types(&trees.types, bits)?;
        self.double_types.fill_types(&trees.double_types, bits)?;
        self.colours.fill_colours(&mut trees.colours, bits);
        self.patterns.fill_patterns(&trees.patterns, bits);
        self.right.fill_distances(&trees.right, bits);
        self.down.fill_distances(&trees.down, bits);
        self.means.fill_means(FirstMean::Unsigned, bits);
        self.difference_means.fill_means(FirstMean::Signed, bits);
        self.runs.fill_runs(&trees.runs, bits);
        Ok(())
    }
}

/// The block whose first sample is at `at`.
#[inline(always)]
fn block_at(plane: &Plane, at: usize) -> std::result::Result<[u8; 64], Damage> {
    let stride = plane.stride();
    let samples = plane.samples().get(at..).and_then(|samples| samples.get(..7 * stride + 8));
    let samples = samples.ok_or("a block is made from a place outside the picture")?;
    let mut block = [0; 64];
    for (row, pixels) in block.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        pixels.copy_from_slice(&samples[row * stride..][..8]);
    }
    Ok(block)
}

#[inline(always)]
fn put(block: &[u8; 64], plane: &mut Plane, at: usize) {
    let stride = plane.stride();
    let samples = &mut plane.samples_mut()[at..];
    for (row, pixels) in block.as_chunks::<8>().0.iter().enumerate() {
        samples[row * stride..][..8].copy_from_slice(pixels);
    }
}

/// Puts a block in double size.
#[inline(always)]
fn put_double(block: &[u8; 64], plane: &mut Plane, at: usize) {
    let stride = plane.stride();
    let samples = &mut plane.samples_mut()[at..];
    for (row, pixels) in block.as_chunks::<8>().0.iter().enumerate() {
        let double: [u8; 16] = std::array::from_fn(|i| pixels[i / 2]);
        samples[2 * row * stride..][..16].copy_from_slice(&double);
        samples[(2 * row + 1) * stride..][..16].copy_from_slice(&double);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{PlaneStream, info, noise, picture, plain_plane, write_coefficients, write_differences};

    /// Decodes a plane of the size of `previous`.
    fn decode(stream: &PlaneStream, previous: &Plane) -> std::result::Result<Plane, Damage> {
        let (width, height) = (previous.width() as u32, previous.height() as u32);
        let bytes = stream.finish(width / 8);
        let mut plane = Picture::new(width, height).y;
        let used = VideoDecoder::new(&info(width, height)).decode_plane(&bytes, previous, &mut plane);
        assert_eq!(used.map_err(|(_, problem)| problem)?, bytes.len());
        Ok(plane)
    }

    fn noise_plane(columns: usize, rows: usize, random: &mut impl FnMut(u32) -> u32) -> Plane {
        let mut plane = Picture::new(8 * columns as u32, 8 * rows as u32).y;
        plane.samples_mut().fill_with(|| random(256) as u8);
        plane
    }

    /// Adds a block of a type that needs no other picture. Returns its samples.
    fn add_new_block(stream: &mut PlaneStream, kind: u8, random: &mut impl FnMut(u32) -> u32) -> [u8; 64] {
        let mut colours = |count| Vec::from_iter((0..count).map(|_| random(256) as u8));
        match kind {
            kind::COLOUR => {
                let colour = colours(1)[0];
                stream.colours.push(colour);
                [colour; 64]
            }
            kind::PATTERN => {
                let (both, patterns) = (colours(2), colours(8));
                stream.colours.extend(&both);
                stream.patterns.extend(&patterns);
                std::array::from_fn(|place| both[usize::from(patterns[place / 8] >> (place % 8) & 1)])
            }
            kind::RAW => {
                let colours = colours(64);
                stream.colours.extend(&colours);
                std::array::from_fn(|place| colours[place])
            }
            kind::PATH => {
                let path = random(16);
                stream.blocks.put(path, 4);
                let mut block = [0; 64];
                let mut rest = PATHS[path as usize].as_slice();
                while rest.len() > 1 {
                    let run = 1 + random(16.min(rest.len() as u32)) as usize;
                    let same = random(2) == 0;
                    let colours = Vec::from_iter((0..if same { 1 } else { run }).map(|_| random(256) as u8));
                    stream.blocks.put(same.into(), 1);
                    stream.runs.push(run as u8 - 1);
                    stream.colours.extend(&colours);
                    for (i, place) in rest[..run].iter().enumerate() {
                        block[usize::from(*place)] = colours[i % colours.len()];
                    }
                    rest = &rest[run..];
                }
                if let [last] = rest {
                    block[usize::from(*last)] = random(256) as u8;
                    stream.colours.push(block[usize::from(*last)]);
                }
                block
            }
            kind::TRANSFORM => {
                let mean = random(2040);
                stream.means.push(mean as i16);
                write_coefficients(&mut stream.blocks, &[0; 64], 0);
                [((32 * mean + 127) >> 8) as u8; 64]
            }
            _ => unreachable!("{kind} needs another picture"),
        }
    }

    /// Adds a block that is made from `previous`. `at` is its place, in blocks.
    fn add_moved_block(
        stream: &mut PlaneStream,
        kind: u8,
        at: [usize; 2],
        previous: &Plane,
        random: &mut impl FnMut(u32) -> u32,
    ) -> [u8; 64] {
        let mut from = [8 * at[0], 8 * at[1]];
        if kind != kind::SAME {
            for (from, end) in from.iter_mut().zip([previous.width(), previous.height()]) {
                *from = random(end.min(*from + 23) as u32 - 7).max(from.saturating_sub(15) as u32) as usize;
            }
            stream.right.push((from[0] as isize - 8 * at[0] as isize) as i8);
            stream.down.push((from[1] as isize - 8 * at[1] as isize) as i8);
        }
        let mut block = std::array::from_fn(|place| previous.row(from[1] + place / 8)[from[0] + place % 8]);
        match kind {
            kind::MOVED_WITH_DIFFERENCES => {
                // The first two numbers are the first two places.
                let differences = [random(200) as i32 - 100, 1 + random(100) as i32];
                let mut values = [0; 64];
                values[..2].copy_from_slice(&differences);
                write_differences(&mut stream.blocks, &values);
                for (sample, difference) in block.iter_mut().zip(differences) {
                    *sample = sample.wrapping_add_signed(difference as i8);
                }
            }
            kind::MOVED_WITH_TRANSFORM => {
                let mean = random(1000) as i32 - 500;
                stream.difference_means.push(mean as i16);
                write_coefficients(&mut stream.blocks, &[0; 64], 0);
                block = block.map(|sample| sample.wrapping_add_signed(((32 * mean + 127) >> 8) as i8));
            }
            _ => {}
        }
        block
    }

    /// A plane without a pattern, with blocks of all types and sizes: its stream, the plane before, and its samples.
    fn random_plane(columns: usize, rows: usize, random: &mut impl FnMut(u32) -> u32) -> (PlaneStream, Plane, Plane) {
        const NEW: [u8; 5] = [kind::PATH, kind::TRANSFORM, kind::COLOUR, kind::PATTERN, kind::RAW];
        let previous = noise_plane(columns, rows, random);
        let mut plane = previous.clone();
        let stride = plane.stride();
        let mut stream = PlaneStream::default();
        let mut is_covered = vec![false; columns];
        for row in 0..rows {
            let mut column = 0;
            while column < columns {
                let at = 8 * (row * stride + column);
                if row % 2 == 1 && is_covered[column] {
                    stream.types.push(kind::DOUBLE);
                    is_covered[column] = false;
                    column += 2;
                    continue;
                }
                if row % 2 == 0 && column + 1 < columns && random(8) == 0 {
                    let kind = NEW[random(5) as usize];
                    stream.types.push(kind::DOUBLE);
                    stream.double_types.push(kind);
                    is_covered[column] = true;
                    let block = add_new_block(&mut stream, kind, random);
                    for (y, x) in (0..256).map(|place| (place / 16, place % 16)) {
                        plane.samples_mut()[at + y * stride + x] = block[y / 2 * 8 + x / 2];
                    }
                    column += 2;
                    continue;
                }
                let kind = [kind::SAME, 2, 3, 4, 5, 6, 7, 8, 9][random(9) as usize];
                stream.types.push(kind);
                let block = if NEW.contains(&kind) {
                    add_new_block(&mut stream, kind, random)
                } else {
                    add_moved_block(&mut stream, kind, [column, row], &previous, random)
                };
                for (place, sample) in block.iter().enumerate() {
                    plane.samples_mut()[at + place / 8 * stride + place % 8] = *sample;
                }
                column += 1;
            }
        }
        (stream, previous, plane)
    }

    #[test]
    fn blocks_of_every_type_and_size_give_their_samples() {
        let mut random = noise(3);
        for case in 0..200 {
            let (stream, previous, expected) = random_plane(9, 6, &mut random);
            let plane = decode(&stream, &previous).unwrap_or_else(|problem| panic!("case {case}: {problem}"));
            for (y, (row, expected)) in plane.rows().zip(expected.rows()).enumerate() {
                assert_eq!(row, expected, "case {case}, row {y}");
            }
        }
    }

    /// Most of these planes decode to something wrong and some to an error. None may cause a panic.
    #[test]
    fn damaged_planes_do_no_harm() {
        let mut random = noise(8);
        let mut errors = 0;
        for _ in 0..300 {
            let (stream, previous, mut plane) = random_plane(9, 6, &mut random);
            let whole = stream.finish(9);
            let mut decoder = VideoDecoder::new(&info(72, 48));
            for _ in 0..10 {
                let mut bytes = whole.clone();
                for _ in 0..1 + random(3) {
                    bytes[random(whole.len() as u32) as usize] ^= 1 << random(8);
                }
                errors += u32::from(decoder.decode_plane(&bytes, &previous, &mut plane).is_err());
            }
        }
        assert!((100..2900).contains(&errors), "{errors} of 3000 planes were errors");
    }

    #[test]
    fn a_picture_has_red_before_blue() {
        let (y, cr, cb) = (plain_plane(4, 2, 100), plain_plane(2, 1, 7), plain_plane(2, 1, 200));
        let before = Picture::new(30, 14);
        let mut decoded = before.clone();
        let mut decoder = VideoDecoder::new(&info(30, 14));
        decoder.decode(&picture([&y, &cr, &cb]), &before, &mut decoded).expect("a whole picture");
        for (plane, size, sample) in
            [(&decoded.y, (30, 14), 100), (&decoded.cb, (15, 7), 200), (&decoded.cr, (15, 7), 7)]
        {
            assert_eq!((plane.width(), plane.height()), size);
            assert!(plane.rows().all(|row| row == vec![sample; size.0]));
        }
    }

    #[test]
    fn impossible_blocks_are_errors() {
        let problem = |stream: &PlaneStream| decode(stream, &Picture::new(32, 16).y).expect_err("the plane is damaged");
        let types = |first: &[u8]| [first, &[kind::SAME; 8][first.len()..]].concat();
        let moved = |right, down| PlaneStream {
            types: types(&[kind::MOVED]),
            right: vec![right],
            down: vec![down],
            ..PlaneStream::default()
        };
        let outside = "a block is made from a place outside the picture";
        assert_eq!([problem(&moved(-1, 0)), problem(&moved(0, 9))], [outside; 2]);
        for (kind, double) in [(10, false), (kind::SAME, true), (kind::MOVED, true), (kind::DOUBLE, true)] {
            let first = if double { kind::DOUBLE } else { kind };
            let stream = PlaneStream { types: types(&[first]), double_types: vec![kind], ..PlaneStream::default() };
            assert_eq!(problem(&stream), "there is no such block type", "type {kind}");
        }
        let mut stream = PlaneStream { types: types(&[kind::PATH]), runs: vec![15; 5], ..PlaneStream::default() };
        stream.colours = vec![1; 100];
        stream.blocks.put(0, 9);
        assert_eq!(decode(&stream, &Picture::new(32, 16).y).err(), None, "four runs of 16 are a block");
        stream.runs = vec![15, 15, 15, 13, 2];
        assert_eq!(problem(&stream), "a run of colours is longer than its block");
        let missing = PlaneStream { types: types(&[kind::COLOUR, kind::COLOUR]), ..PlaneStream::default() };
        assert_eq!(problem(&missing), "a block needs more values than its row was given");
    }

    #[test]
    fn a_cut_off_picture_is_an_error() {
        let mut random = noise(4);
        let mut plane = |columns, rows| {
            let mut stream = PlaneStream::default();
            for _ in 0..columns * rows {
                stream.types.push(kind::RAW);
                add_new_block(&mut stream, kind::RAW, &mut random);
            }
            stream.finish(columns)
        };
        let packet = picture([&plane(4, 2), &plane(2, 1), &plane(2, 1)]);
        let before = Picture::new(32, 16);
        let mut decoded = before.clone();
        let mut decoder = VideoDecoder::new(&info(32, 16));
        decoder.decode(&packet, &before, &mut decoded).expect("a whole picture");
        // The last word may hold nothing but filling.
        for length in 0..packet.len() - 4 {
            assert!(decoder.decode(&packet[..length], &before, &mut decoded).is_err(), "{length} bytes");
        }
    }
}
