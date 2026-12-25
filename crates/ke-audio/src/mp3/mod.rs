//! MPEG layer 3 sound. Speech and most music of both games are stored in it.
//!
//! Every frame gives the same number of samples, also a damaged one, which is silent. So the length of a file is known from
//! its headers alone. The samples that an encoder adds at both ends stay in, as in the original: its lines begin 70 ms
//! after they are started.

mod bits;
mod header;
mod side;
mod spectrum;
mod synthesis;
mod tables;

use std::ops::Range;

use bits::Bits;
pub(crate) use header::Header;
use side::{Bands, Granule, Side};
use synthesis::Channel;

/// How far back the samples of a frame can begin.
const MOST_BEFORE: usize = 511;

/// Goes through the frames of a file and passes over everything else.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cursor {
    place: usize,
    /// The header of the first frame. All others are of its kind.
    kind: Option<Header>,
    /// Whether a frame ended at `place`.
    follows: bool,
}

impl Cursor {
    pub fn new(bytes: &[u8]) -> Self {
        Self { place: skip_tag(bytes), kind: None, follows: false }
    }

    /// The next whole frame.
    pub fn next(&mut self, bytes: &[u8]) -> Option<(Header, Range<usize>)> {
        while let Some(rest) = bytes.get(self.place..).filter(|rest| !rest.is_empty()) {
            let found = Header::read(rest).filter(|header| {
                self.kind.is_none_or(|kind| kind.goes_with(*header))
                    && header.size() <= rest.len()
                    // Four bytes look like a header by chance now and then, so one that doesn't follow a frame has to be
                    // followed by one.
                    && (self.follows || is_followed(*header, rest))
            });
            let start = self.place;
            self.follows = found.is_some();
            let Some(header) = found else {
                self.place += 1;
                continue;
            };
            self.place += header.size();
            self.kind.get_or_insert(header);
            return Some((header, start..self.place));
        }
        None
    }
}

/// Whether an MP3 file starts with `bytes`.
pub(crate) fn starts(bytes: &[u8]) -> bool {
    let rest = bytes.get(skip_tag(bytes)..).unwrap_or_default();
    Header::read(rest).is_some_and(|header| header.size() <= rest.len() && is_followed(header, rest))
}

fn is_followed(header: Header, bytes: &[u8]) -> bool {
    match bytes.get(header.size()..).unwrap_or_default() {
        [] => true,
        next => next.starts_with(b"TAG") || Header::read(next).is_some_and(|next| next.goes_with(header)),
    }
}

/// Where the frames begin after a tag with the title of the piece.
fn skip_tag(bytes: &[u8]) -> usize {
    match bytes {
        // The highest bit of each byte of the size is unused. Bit 4 of the flags announces a copy of the ten bytes at the end.
        &[b'I', b'D', b'3', _, _, flags, a, b, c, d, ..] => {
            let size = [a, b, c, d].into_iter().fold(0, |size, byte| size << 7 | usize::from(byte & 127));
            size + if flags & 0x10 != 0 { 20 } else { 10 }
        }
        _ => 0,
    }
}

/// Decodes a file from its first frame to its last.
#[derive(Clone, Debug)]
pub(crate) struct Decoder {
    cursor: Cursor,
    /// The last bytes of samples of the frames before.
    before: Vec<u8>,
    channels: [Channel; 2],
}

impl Decoder {
    pub fn new(bytes: &[u8]) -> Self {
        Self { cursor: Cursor::new(bytes), before: Vec::new(), channels: [const { Channel::new() }; 2] }
    }

    /// Adds the samples of the next frame to `out`. Returns whether there was one.
    pub fn next(&mut self, bytes: &[u8], out: &mut Vec<[f32; 2]>) -> bool {
        let Some((header, range)) = self.cursor.next(bytes) else { return false };
        let body = bytes[range].get(header.side_start()..).unwrap_or_default();
        let (side, main) = body.split_at(header.side_size().min(body.len()));

        let old = self.before.len();
        self.before.extend(main);
        let first = out.len();
        out.resize(first + header.samples(), [0.0; 2]);
        let whole = Side::read(header, side).filter(|side| side.fits(old, main.len()));
        let main = whole.map(|side| &self.before[old - side.before..]).unwrap_or_default();
        let granules = whole.map_or([[Granule::default(); 2]; 2], |side| side.granules);
        play(header, &granules, main, &mut self.channels, &mut out[first..]);

        let surplus = self.before.len().saturating_sub(MOST_BEFORE);
        self.before.drain(..surplus);
        true
    }
}

fn play(header: Header, granules: &[[Granule; 2]; 2], main: &[u8], channels: &mut [Channel; 2], out: &mut [[f32; 2]]) {
    let mut bits = Bits::new(main);
    let count = header.channels().count();
    let mut kept = [[0; 39]; 2];
    for (granule, out) in granules.iter().zip(out.as_chunks_mut::<576>().0) {
        let bands: [Bands; 2] = std::array::from_fn(|channel| Bands::new(header, &granule[channel]));
        let mut spectra = [[0.0; 576]; 2];
        for channel in 0..count {
            let kept = &mut kept[channel];
            spectra[channel] =
                spectrum::read(header, &granule[channel], &bands[channel], channel == 1, &mut bits, kept);
        }
        // Only MPEG 2 keeps the width of the steps between left and right with the right channel's scale factors.
        spectrum::separate(header, &granule[1], &bands[1], &mut kept[1], &mut spectra);
        for channel in 0..count {
            let samples = channels[channel].play(spectra[channel], &granule[channel], &bands[channel]);
            for (frame, sample) in out.iter_mut().zip(samples) {
                frame[channel] = sample;
            }
        }
        if count == 1 {
            for frame in out {
                frame[1] = frame[0];
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// MPEG 1, 128 kilobits, 44.1 kHz, one channel.
    const HEADER: [u8; 4] = [0xff, 0xfb, 0x90, 0xc0];
    const FRAME: usize = 417;
    const SIDE: usize = 17;

    /// Writes numbers bit by bit.
    #[derive(Default)]
    struct Writer {
        bytes: Vec<u8>,
        bits: usize,
    }

    impl Writer {
        fn put(&mut self, count: usize, value: u32) {
            for bit in (0..count).rev() {
                if self.bits.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                let last = self.bytes.len() - 1;
                self.bytes[last] |= ((value >> bit & 1) as u8) << (7 - self.bits % 8);
                self.bits += 1;
            }
        }
    }

    /// The values of a granule with 1 or -1 at one line of the spectrum and nothing else, in the first code book.
    fn single_line(line: usize, is_negative: bool) -> Writer {
        let mut values = Writer::default();
        for _ in 0..line / 2 {
            values.put(1, 1);
        }
        if line.is_multiple_of(2) {
            values.put(2, 0b01)
        } else {
            values.put(3, 0b001)
        }
        values.put(1, is_negative.into());
        values
    }

    /// Frames that sound like a steady tone at [`hertz`]. Each keeps its values in the frame before, as far
    /// as `before` bytes allow.
    pub(crate) fn tone(frames: usize, line: usize, before: usize) -> Vec<u8> {
        let mut sides = Vec::new();
        let mut mains: Vec<Vec<u8>> = Vec::new();
        for frame in 0..frames {
            let mut side = Writer::default();
            side.put(9, if frame == 0 { 0 } else { before as u32 });
            side.put(5 + 4, 0);
            let mut main = Writer::default();
            for granule in 0..2 {
                let values = single_line(line, granule == 1);
                side.put(12, values.bits as u32);
                side.put(9, line as u32 / 2 + 1);
                side.put(8, 210); // as loud as stored
                side.put(4 + 1, 0);
                side.put(15, 0b00001_00001_00001);
                side.put(4 + 3 + 3, 0);
                for bit in 0..values.bits {
                    main.put(1, u32::from(values.bytes[bit / 8] >> (7 - bit % 8) & 1));
                }
            }
            sides.push(side.bytes);
            mains.push(main.bytes);
        }
        let room = FRAME - HEADER.len() - SIDE;
        let mut main = Vec::new();
        for (frame, values) in mains.iter().enumerate() {
            let start = if frame == 0 { 0 } else { frame * room - before };
            assert!(main.len() <= start, "the values of the frame before need this room");
            main.resize(start, 0);
            main.extend(values);
        }
        main.resize(frames * room, 0);
        let frames = sides.iter().zip(main.chunks_exact(room));
        frames.flat_map(|(side, main)| [&HEADER, side.as_slice(), main].concat()).collect()
    }

    /// The frequency of a [`tone`]. Where two blocks overlap, sine and cosine of the line's own frequency add up to one that is
    /// half a line higher or lower. With a sign that changes from block to block it is higher for the even lines of a part.
    fn hertz(line: usize) -> f64 {
        (line + usize::from((line % 18).is_multiple_of(2))) as f64 * 22050.0 / 576.0
    }

    fn decode(bytes: &[u8]) -> Vec<f32> {
        let mut decoder = Decoder::new(bytes);
        let mut out = Vec::new();
        while decoder.next(bytes, &mut out) {}
        out.into_iter().map(|[left, _]| left).collect()
    }

    /// How strong a frequency is in a sound, as the height of its wave.
    fn strength(sound: &[f32], hertz: f64) -> f64 {
        let (mut sine, mut cosine) = (0.0, 0.0);
        for (time, sample) in sound.iter().enumerate() {
            let angle = std::f64::consts::TAU * hertz * time as f64 / 44100.0;
            sine += f64::from(*sample) * angle.sin();
            cosine += f64::from(*sample) * angle.cos();
        }
        2.0 * sine.hypot(cosine) / sound.len() as f64
    }

    #[test]
    fn a_line_of_the_spectrum_is_a_tone_of_its_frequency() {
        for line in [13, 20, 100, 251] {
            let sound = decode(&tone(20, line, 0));
            assert_eq!(sound.len(), 20 * 1152);
            let steady = &sound[4000..20_000];
            let height = strength(steady, hertz(line));
            assert!((height - 1.0).abs() < 0.01, "line {line} has the height {height}");
            // A line on its own leaves a faint mirror image across the edge of its part, so this looks further away.
            assert!(strength(steady, hertz(line + 30)) < 0.005, "line {line}");
        }
    }

    #[test]
    fn values_can_begin_in_the_frame_before() {
        assert_eq!(decode(&tone(6, 40, 300)), decode(&tone(6, 40, 0)));
    }

    #[test]
    fn a_frame_that_lost_its_beginning_is_silent_and_as_long() {
        let whole = tone(6, 40, 300);
        let rest = decode(&whole[FRAME..]);
        assert_eq!(rest.len(), 5 * 1152);
        assert!(rest[..1152].iter().all(|sample| *sample == 0.0));
        assert!((strength(&rest[3 * 1152..], hertz(40)) - 1.0).abs() < 0.01);
    }

    #[test]
    fn passes_over_everything_that_is_no_frame() {
        let clean = tone(4, 40, 0);
        let count = |bytes: &[u8]| {
            let mut cursor = Cursor::new(bytes);
            std::iter::from_fn(|| cursor.next(bytes)).count()
        };
        assert_eq!(count(&clean), 4);
        assert_eq!(count(&clean[..clean.len() - 1]), 3, "the last frame is cut off");
        assert_eq!(count(&[&clean[..2 * FRAME], b"junk\xff\xfb", &clean[2 * FRAME..]].concat()), 4);
        let mut tagged = b"ID3\x03\0\0\0\0\x01\x02".to_vec();
        tagged.resize(10 + 130, 0xff);
        tagged.extend(&clean);
        tagged.extend(b"TAG");
        tagged.resize(tagged.len() + 125, 0xff);
        assert!(starts(&tagged));
        assert_eq!(count(&tagged), 4);
        assert!(!starts(b"ID3\x03\0\0\0\0\x01\x02"));
        assert_eq!(count(&[0xff; 100]), 0);
    }

    #[test]
    fn damaged_frames_never_stop_the_decoder() {
        let mut state = 1_u32;
        let mut random = || {
            state = state.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
            (state >> 24) as u8
        };
        // One channel and joint stereo with everything it can do, of MPEG 1, 2 and 2.5.
        for header in [HEADER, [0xff, 0xfb, 0x90, 0x70], [0xff, 0xf3, 0x90, 0x70], [0xff, 0xe3, 0x98, 0xc0]] {
            let size = Header::read(&header).expect("a header").size();
            let mut bytes = Vec::new();
            for _ in 0..500 {
                bytes.extend(header);
                bytes.extend(std::iter::repeat_with(&mut random).take(size - header.len()));
            }
            let sound = decode(&bytes);
            assert_eq!(sound.len(), 500 * Header::read(&header).expect("a header").samples());
            assert!(sound.iter().all(|sample| sample.is_finite()));
        }
    }
}
