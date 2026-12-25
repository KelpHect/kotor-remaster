use crate::bits::Bits;
use crate::error::Damage;
use crate::tree::Tree;

/// How often the last block type is repeated for the code values from 12 to 15 (0x3004f848).
const TYPE_RUNS: [usize; 4] = [4, 8, 12, 32];

/// Values of one kind for the blocks of a plane. They come in chunks: before a row of blocks starts, every kind whose
/// chunk is used up gets the next one.
#[derive(Debug)]
pub(crate) struct Bundle<T> {
    chunk: Vec<T>,
    next: usize,
    /// How many bits the size of a chunk has.
    size_bits: u32,
    /// Whether an empty chunk said that no more follow in this plane.
    ended: bool,
}

/// How the first value of a chunk of mean values is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FirstMean {
    /// As 11 bits, for blocks that are coded on their own.
    Unsigned,
    /// As 10 bits and a sign, for blocks that are added to a part of the picture before.
    Signed,
}

/// The codes for the two halves of a colour. That of the high half depends on the high half before.
#[derive(Debug, Default)]
pub(crate) struct ColourTrees {
    high: [Tree; 16],
    low: Tree,
    last: u8,
}

/// How many bits the size of a chunk has, where a row of blocks needs up to `most` values (0x3001d3b0).
fn size_bits(most: usize) -> u32 {
    ((most + 511).ilog2() + 1).min(15)
}

impl<T: Copy + Default> Bundle<T> {
    /// Reserves memory for planes whose rows of blocks need up to `most` values.
    pub(crate) fn new(most: usize) -> Self {
        let size_bits = size_bits(most);
        Self { chunk: Vec::with_capacity(1 << size_bits), next: 0, size_bits, ended: false }
    }

    /// Starts with a new plane, whose rows of blocks need up to `most` values.
    pub(crate) fn start(&mut self, most: usize) {
        self.chunk.clear();
        (self.next, self.size_bits, self.ended) = (0, size_bits(most), false);
    }

    /// Makes room for the next chunk, if one is due.
    fn next_chunk(&mut self, bits: &mut Bits<'_>) -> Option<&mut [T]> {
        if self.next < self.chunk.len() || self.ended {
            return None;
        }
        let size = bits.read(self.size_bits) as usize;
        self.ended = size == 0;
        self.next = 0;
        self.chunk.clear();
        self.chunk.resize(size, T::default());
        (!self.ended).then_some(&mut self.chunk)
    }

    /// The next value.
    #[inline(always)]
    pub(crate) fn take(&mut self) -> Result<T, Damage> {
        let value = self.chunk.get(self.next).copied().ok_or("a block needs more values than its row was given")?;
        self.next += 1;
        Ok(value)
    }

    /// The next `count` values.
    #[inline(always)]
    pub(crate) fn take_many(&mut self, count: usize) -> Result<&[T], Damage> {
        let values = self.chunk.get(self.next..self.next + count);
        self.next += count;
        values.ok_or("a block needs more values than its row was given")
    }
}

impl Bundle<u8> {
    /// Block types, with runs of equal ones (0x3001c190).
    pub(crate) fn fill_types(&mut self, tree: &Tree, bits: &mut Bits<'_>) -> Result<(), Damage> {
        let Some(chunk) = self.next_chunk(bits) else { return Ok(()) };
        if bits.flag() {
            chunk.fill(bits.read(4) as u8);
            return Ok(());
        }
        let (mut at, mut last) = (0, 0);
        while at < chunk.len() {
            bits.fill();
            let value = tree.value(bits);
            let run = match value.checked_sub(12) {
                Some(run) => TYPE_RUNS[usize::from(run % 4)],
                None => {
                    last = value;
                    1
                }
            };
            chunk.get_mut(at..at + run).ok_or("a run of block types is longer than its chunk")?.fill(last);
            at += run;
        }
        Ok(())
    }

    /// Lengths of runs of colours (0x3001c980).
    pub(crate) fn fill_runs(&mut self, tree: &Tree, bits: &mut Bits<'_>) {
        let Some(chunk) = self.next_chunk(bits) else { return };
        if bits.flag() {
            return chunk.fill(bits.read(4) as u8);
        }
        for value in chunk {
            bits.fill();
            *value = tree.value(bits);
        }
    }

    /// Rows of a pattern of two colours, one bit for each pixel (0x3001cb70).
    pub(crate) fn fill_patterns(&mut self, tree: &Tree, bits: &mut Bits<'_>) {
        for value in self.next_chunk(bits).unwrap_or_default() {
            bits.fill();
            *value = tree.value(bits) | tree.value(bits) << 4;
        }
    }

    /// Colours (0x3001c6d0).
    pub(crate) fn fill_colours(&mut self, trees: &mut ColourTrees, bits: &mut Bits<'_>) {
        let Some(chunk) = self.next_chunk(bits) else { return };
        if bits.flag() {
            bits.fill();
            return chunk.fill(trees.colour(bits));
        }
        const AT_ONCE: usize = (Bits::FILLED / (2 * Tree::LONGEST)) as usize;
        for some in chunk.chunks_mut(AT_ONCE) {
            bits.fill();
            for colour in some {
                *colour = trees.colour(bits);
            }
        }
    }
}

impl Bundle<i8> {
    /// Distances in pixels (0x3001cd70).
    pub(crate) fn fill_distances(&mut self, tree: &Tree, bits: &mut Bits<'_>) {
        let Some(chunk) = self.next_chunk(bits) else { return };
        if bits.flag() {
            let distance = bits.read(4) as i32;
            return chunk.fill(with_sign(distance, bits) as i8);
        }
        for value in chunk {
            bits.fill();
            let distance = tree.value(bits).into();
            *value = with_sign(distance, bits) as i8;
        }
    }
}

impl Bundle<i16> {
    /// Mean values of blocks, as differences from one to the next (0x3001cfe0).
    pub(crate) fn fill_means(&mut self, first: FirstMean, bits: &mut Bits<'_>) {
        let Some((start, rest)) = self.next_chunk(bits).and_then(|chunk| chunk.split_first_mut()) else { return };
        let mut mean = match first {
            FirstMean::Unsigned => bits.read(11) as i32,
            FirstMean::Signed => {
                let size = bits.read(10) as i32;
                with_sign(size, bits)
            }
        };
        *start = mean as i16;
        for some in rest.chunks_mut(8) {
            let width = bits.read(4);
            for value in some {
                let size = bits.read(width) as i32;
                mean += with_sign(size, bits);
                *value = mean as i16;
            }
        }
    }
}

impl ColourTrees {
    /// Reads the codes (0x3001c120).
    pub(crate) fn read(bits: &mut Bits<'_>) -> Self {
        Self { high: std::array::from_fn(|_| Tree::read(bits)), low: Tree::read(bits), last: 0 }
    }

    /// The next colour. Twice [`Tree::LONGEST`] bits have to be filled in.
    #[inline(always)]
    fn colour(&mut self, bits: &mut Bits<'_>) -> u8 {
        self.last = self.high[usize::from(self.last % 16)].value(bits);
        self.last << 4 | self.low.value(bits)
    }
}

/// Reads the sign of a number. Only zero has none.
#[inline(always)]
fn with_sign(size: i32, bits: &mut Bits<'_>) -> i32 {
    if size != 0 && bits.flag() { -size } else { size }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::BitWriter;

    /// How many bits the size of a chunk has in the narrowest planes.
    const SIZE_BITS: u32 = 10;

    fn stream(values: &[(u32, u32)]) -> BitWriter {
        let mut stream = BitWriter::default();
        values.iter().for_each(|(value, count)| stream.put(*value, *count));
        stream
    }

    /// The code that writes every value as it is.
    fn plain() -> Tree {
        Tree::read(&mut Bits::new(&[0]))
    }

    /// Fills a bundle once and takes all it got.
    fn values<T: Copy + Default>(stream: &BitWriter, fill: impl FnOnce(&mut Bundle<T>, &mut Bits<'_>)) -> Vec<T> {
        let mut bundle = Bundle::new(1);
        fill(&mut bundle, &mut Bits::new(&stream.bytes));
        std::iter::from_fn(|| bundle.take().ok()).collect()
    }

    #[test]
    fn a_chunk_lasts_until_it_is_used_up() {
        let stream = stream(&[(2, SIZE_BITS), (0xab, 8), (0xcd, 8), (1, SIZE_BITS), (0xef, 8), (0, SIZE_BITS), (7, 4)]);
        let (mut bits, tree) = (Bits::new(&stream.bytes), plain());
        let mut patterns = Bundle::new(1);
        for expected in [Ok(0xab), Ok(0xcd), Ok(0xef), Err(()), Err(())] {
            patterns.fill_patterns(&tree, &mut bits);
            assert_eq!(patterns.take().map_err(|_| ()), expected);
        }
        assert_eq!(bits.read(4), 7, "nothing is read behind the empty chunk");
        patterns.start(1);
        assert!(patterns.take().is_err());
    }

    #[test]
    fn sizes_have_as_many_bits_as_the_original_gives_them() {
        // The widest values of the games, and the largest that fits.
        for (most, bits) in
            [(20, 10), (80, 10), (200, 10), (512, 10), (513, 11), (12_800, 14), (15_873, 15), (32_768, 15)]
        {
            assert_eq!(size_bits(most), bits, "{most}");
        }
    }

    #[test]
    fn types_can_repeat_the_one_before() {
        let types = |values: &[(u32, u32)]| {
            let mut bundle = Bundle::new(1);
            let filled = bundle.fill_types(&plain(), &mut Bits::new(&stream(values).bytes));
            filled.map(|()| Vec::from_iter(std::iter::from_fn(|| bundle.take().ok())))
        };
        let runs = [
            (63, SIZE_BITS),
            (0, 1),
            (12, 4),
            (5, 4),
            (13, 4),
            (2, 4),
            (14, 4),
            (15, 4),
            (9, 4),
            (9, 4),
            (9, 4),
            (9, 4),
            (1, 4),
        ];
        let expected = [vec![0; 4], vec![5; 9], vec![2; 45], vec![9; 4], vec![1]].concat();
        assert_eq!(types(&runs), Ok(expected));
        assert_eq!(types(&[(6, SIZE_BITS), (1, 1), (9, 4)]), Ok(vec![9; 6]), "one for all");
        assert!(types(&[(6, SIZE_BITS), (0, 1), (13, 4)]).is_err(), "a run of 8 doesn't fit");
    }

    #[test]
    fn one_value_can_stand_for_a_whole_chunk() {
        let runs = stream(&[(3, SIZE_BITS), (1, 1), (11, 4)]);
        assert_eq!(values(&runs, |bundle, bits| bundle.fill_runs(&plain(), bits)), [11; 3]);
        let distances = stream(&[(3, SIZE_BITS), (1, 1), (11, 4), (1, 1)]);
        assert_eq!(values(&distances, |bundle, bits| bundle.fill_distances(&plain(), bits)), [-11; 3]);
        let colours = stream(&[(0, 32), (0, 32), (0, 4), (5, SIZE_BITS), (1, 1), (0xc, 4), (0x3, 4)]);
        let colours = values(&colours, |bundle, bits| bundle.fill_colours(&mut ColourTrees::read(bits), bits));
        assert_eq!(colours, [0xc3; 5]);
    }

    #[test]
    fn distances_have_signs_and_zero_has_none() {
        let distances = stream(&[(4, SIZE_BITS), (0, 1), (5, 4), (1, 1), (0, 4), (15, 4), (0, 1), (15, 4), (1, 1)]);
        assert_eq!(values(&distances, |bundle, bits| bundle.fill_distances(&plain(), bits)), [-5, 0, 15, -15]);
    }

    /// Eleven means: the first, eight steps of 3 bits, and two of no bits.
    #[test]
    fn means_are_steps_from_the_first() {
        let steps = [(3, 4), (7, 3), (0, 1), (0, 3), (1, 3), (1, 1), (2, 3), (1, 1)];
        let rest = [(0, 12), (0, 4)];
        let unsigned = stream(&[&[(11, SIZE_BITS), (2047, 11)], &steps[..], &rest[..]].concat());
        let unsigned = values(&unsigned, |bundle, bits| bundle.fill_means(FirstMean::Unsigned, bits));
        assert_eq!(unsigned, [2047, 2054, 2054, 2053, 2051, 2051, 2051, 2051, 2051, 2051, 2051]);
        let signed = stream(&[&[(11, SIZE_BITS), (1000, 10), (1, 1)], &steps[..], &rest[..]].concat());
        let signed = values(&signed, |bundle, bits| bundle.fill_means(FirstMean::Signed, bits));
        assert_eq!(signed[..5], [-1000, -993, -993, -994, -996]);
    }

    /// Each high half chooses the code for the next one.
    #[test]
    fn the_code_of_a_colour_depends_on_the_one_before() {
        let mut stream = BitWriter::default();
        for before in 0..16 {
            // Code 1 with the value 15 - before in front, whose word is a single 0.
            [(1, 4), (1, 1), (0, 3), (15 - before, 4)].iter().for_each(|(value, count)| stream.put(*value, *count));
        }
        [(0, 4), (3, SIZE_BITS), (0, 1)].iter().for_each(|(value, count)| stream.put(*value, *count));
        for low in [1, 2, 3] {
            stream.put(0, 1);
            stream.put(low, 4);
        }
        let colours = values(&stream, |bundle, bits| bundle.fill_colours(&mut ColourTrees::read(bits), bits));
        assert_eq!(colours, [0xf1, 0x02, 0xf3]);
    }
}
