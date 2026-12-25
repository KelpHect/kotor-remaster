use std::sync::Arc;

use ke_formats::Result;

use crate::adpcm;
use crate::file::{Channels, Coding, Layout, SoundInfo};
use crate::mp3;

/// How many frames of plain samples are converted at once.
const PLAIN_CHUNK: usize = 1024;

/// Decodes a sound file a part at a time.
///
/// It always gives as many frames as [`SoundInfo::frames`] says. A sound with one channel has the same samples left and right.
#[derive(Clone, Debug)]
pub struct Decoder {
    bytes: Arc<[u8]>,
    layout: Layout,
    state: State,
    /// Frames that were decoded together, of which the first `taken` have gone out.
    ready: Vec<[f32; 2]>,
    taken: usize,
}

#[derive(Clone, Debug)]
enum State {
    /// The next byte.
    Plain(usize),
    Mp3(Box<mp3::Decoder>),
}

impl State {
    fn new(bytes: &[u8], layout: &Layout) -> Self {
        match layout.coding {
            Coding::Mp3 => Self::Mp3(Box::new(mp3::Decoder::new(&bytes[layout.data.clone()]))),
            _ => Self::Plain(layout.data.start),
        }
    }
}

impl Decoder {
    /// Starts at the beginning of the file.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged, cut off or in a format the games don't use.
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Result<Self> {
        let bytes = bytes.into();
        let layout = Layout::read(&bytes)?;
        let state = State::new(&bytes, &layout);
        Ok(Self { bytes, layout, state, ready: Vec::new(), taken: 0 })
    }

    /// What the file holds.
    pub fn info(&self) -> SoundInfo {
        self.layout.info
    }

    /// Fills `out` with the next frames, left and right, and returns how many there were. Fewer than asked for means that the
    /// sound is over.
    pub fn read(&mut self, out: &mut [[f32; 2]]) -> usize {
        let mut filled = 0;
        while filled < out.len() && (self.taken < self.ready.len() || self.decode_more()) {
            let ready = &self.ready[self.taken..];
            let count = ready.len().min(out.len() - filled);
            out[filled..filled + count].copy_from_slice(&ready[..count]);
            self.taken += count;
            filled += count;
        }
        filled
    }

    /// Goes back to the beginning.
    pub fn rewind(&mut self) {
        self.state = State::new(&self.bytes, &self.layout);
        self.ready.clear();
        self.taken = 0;
    }

    fn decode_more(&mut self) -> bool {
        self.ready.clear();
        self.taken = 0;
        let Layout { info, coding, ref data } = self.layout;
        let place = match &mut self.state {
            State::Mp3(decoder) => return decoder.next(&self.bytes[data.clone()], &mut self.ready),
            State::Plain(place) => place,
        };
        let channels = info.channels.count();
        let size = match coding {
            Coding::Pcm8 => PLAIN_CHUNK * channels,
            Coding::Pcm16 => PLAIN_CHUNK * channels * 2,
            Coding::Adpcm(block) => block,
            Coding::Mp3 => unreachable!("it has a decoder of its own"),
        };
        let part = &self.bytes[*place..data.end.min(*place + size)];
        *place += part.len();
        match coding {
            Coding::Pcm8 => self.ready.extend(frames(info.channels, part, |[byte]| (f32::from(byte) - 128.0) / 128.0)),
            Coding::Pcm16 => {
                let sample = |bytes| f32::from(i16::from_le_bytes(bytes)) / 32768.0;
                self.ready.extend(frames(info.channels, part, sample));
            }
            _ => adpcm::decode(part, info.channels, &mut self.ready),
        }
        !self.ready.is_empty()
    }
}

/// The whole frames in `bytes`, whose samples have `N` bytes each.
fn frames<const N: usize>(
    channels: Channels,
    bytes: &[u8],
    sample: impl Fn([u8; N]) -> f32,
) -> impl Iterator<Item = [f32; 2]> {
    bytes.as_chunks().0.chunks_exact(channels.count()).map(move |frame| {
        let left = sample(frame[0]);
        [left, frame.get(1).map_or(left, |right| sample(*right))]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::wave;

    fn all(decoder: &mut Decoder) -> Vec<[f32; 2]> {
        let mut out = vec![[f32::NAN; 2]; decoder.info().frames as usize + 1];
        let count = decoder.read(&mut out);
        out.truncate(count);
        out
    }

    #[test]
    fn plain_samples_keep_their_value() {
        let mut bytes = Decoder::new(wave(1, 1, 22050, 1, 8, &[0, 128, 255])).expect("a WAV file");
        assert_eq!(all(&mut bytes), [[-1.0; 2], [0.0; 2], [127.0 / 128.0; 2]]);
        let samples: Vec<u8> = [i16::MIN, i16::MAX, 0, 1].into_iter().flat_map(i16::to_le_bytes).collect();
        let mut words = Decoder::new(wave(1, 2, 44100, 4, 16, &samples)).expect("a WAV file");
        assert_eq!(all(&mut words), [[-1.0, 32767.0 / 32768.0], [0.0, 1.0 / 32768.0]]);
    }

    #[test]
    fn parts_are_the_same_as_the_whole() {
        let data: Vec<u8> = (0..5000_u32).map(|n| (n * n % 251) as u8).collect();
        for file in
            [wave(1, 2, 22050, 4, 16, &data), wave(1, 1, 22050, 1, 8, &data), wave(0x11, 2, 44100, 512, 4, &data)]
        {
            let mut decoder = Decoder::new(file).expect("a WAV file");
            let whole = all(&mut decoder);
            assert_eq!(whole.len() as u64, decoder.info().frames);
            assert_eq!(decoder.read(&mut [[0.0; 2]; 4]), 0, "the sound is over");

            decoder.rewind();
            let mut parts: Vec<[f32; 2]> = Vec::new();
            for size in [1, 7, 1023, 1024, 1025].into_iter().cycle() {
                let mut part = vec![[f32::NAN; 2]; size];
                let count = decoder.read(&mut part);
                parts.extend(&part[..count]);
                if count < size {
                    break;
                }
            }
            assert_eq!(parts, whole);
        }
    }
}
