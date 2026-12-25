use std::ops::Range;
use std::time::Duration;

use ke_formats::{FormatError, Reader, Result};

use crate::adpcm;
use crate::mp3::{self, Cursor};

/// Where the sound begins in the files that hide it behind the first frame of an MP3 file. K1 0x005dbd30.
const DISGUISE: usize = 0x1d6;

/// What a sound file holds, without its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundInfo {
    /// Frames per second. A frame is one sample for each channel.
    pub rate: u32,
    /// How many ears it was recorded for.
    pub channels: Channels,
    /// Its exact length in frames.
    pub frames: u64,
}

/// How many channels a sound has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    /// One.
    Mono,
    /// Left and right.
    Stereo,
}

impl SoundInfo {
    /// Reads what a sound file of the games holds, whatever it is dressed up as. No sample is decoded, but the whole file
    /// is needed: an MP3 file doesn't say how long it is, so its frames are counted.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged, cut off or in a format the games don't use.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        Ok(Layout::read(bytes)?.info)
    }

    /// How long it plays at its own speed.
    pub fn duration(&self) -> Duration {
        Duration::from_nanos((u128::from(self.frames) * 1_000_000_000 / u128::from(self.rate)) as u64)
    }

    /// How long it plays at its own speed, in whole milliseconds as the games count.
    pub fn milliseconds(&self) -> u32 {
        (self.frames * 1000 / u64::from(self.rate)) as u32
    }
}

impl Channels {
    fn new(count: u16) -> Option<Self> {
        match count {
            1 => Some(Self::Mono),
            2 => Some(Self::Stereo),
            _ => None,
        }
    }

    /// The number of channels.
    pub fn count(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }
}

/// How the samples are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Coding {
    /// Unsigned bytes.
    Pcm8,
    /// Signed 16-bit numbers.
    Pcm16,
    /// IMA ADPCM in blocks of this many bytes.
    Adpcm(usize),
    /// MPEG layer 3.
    Mp3,
}

/// A sound file taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub info: SoundInfo,
    pub coding: Coding,
    /// The bytes of the samples.
    pub data: Range<usize>,
}

impl Layout {
    /// The games store sounds in four ways: as a WAV file; as a WAV file behind the first `DISGUISE` bytes of an MP3 file; as
    /// an MP3 file behind the header of an empty WAV file; and as a plain MP3 file.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if is_wave(bytes) {
            // The size in the header covers only the header when music or speech follows it. K1 0x005dbd30.
            let end = Reader::new("WAV", bytes).at(4)?.u32()? as usize + 8;
            if let Some(hidden) = bytes.get(end..).filter(|rest| mp3::starts(rest)) {
                return Self::mp3(bytes, bytes.len() - hidden.len());
            }
            return Self::wave(bytes, 0);
        }
        if bytes.get(DISGUISE..).is_some_and(is_wave) {
            return Self::wave(bytes, DISGUISE);
        }
        if mp3::starts(bytes) {
            return Self::mp3(bytes, 0);
        }
        Err(Reader::new("sound", bytes).error("neither a WAV nor an MP3 file"))
    }

    fn mp3(bytes: &[u8], start: usize) -> Result<Self> {
        let part = &bytes[start..];
        let mut cursor = Cursor::new(part);
        let mut frames = std::iter::from_fn(|| cursor.next(part));
        let error = || FormatError { format: "MP3", offset: start, problem: "no frame".into() };
        let (first, _) = frames.next().ok_or_else(error)?;
        let count = 1 + frames.count();
        let info =
            SoundInfo { rate: first.rate(), channels: first.channels(), frames: (count * first.samples()) as u64 };
        Ok(Self { info, coding: Coding::Mp3, data: start..bytes.len() })
    }

    fn wave(bytes: &[u8], start: usize) -> Result<Self> {
        let mut reader = Reader::new("WAV", bytes).at(start + 12)?;
        let mut format = None;
        loop {
            let id = reader.array::<4>()?;
            let size = reader.u32()? as usize;
            let body = reader.offset();
            match &id {
                b"fmt " => format = Some(Format::read(&mut reader.clone())?),
                b"data" => {
                    let format = format.ok_or_else(|| reader.error("the samples come before their format"))?;
                    reader.bytes(size)?;
                    return format.layout(body, size).map_err(|problem| reader.error(problem));
                }
                _ => {}
            }
            // Chunks start at even places.
            reader = reader.at(body.saturating_add(size).saturating_add(size & 1))?;
        }
    }
}

fn is_wave(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")
}

/// The format chunk of a WAV file.
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    block: u16,
    bits: u16,
}

impl Format {
    const PCM: u16 = 1;
    const IMA_ADPCM: u16 = 0x11;
    /// The tag proper stands further back, but the games and their mods use this only for PCM.
    const EXTENSIBLE: u16 = 0xfffe;

    fn read(reader: &mut Reader<'_>) -> Result<Self> {
        let (tag, channels, rate) = (reader.u16()?, reader.u16()?, reader.u32()?);
        let _bytes_per_second = reader.u32()?;
        Ok(Self { tag, channels, rate, block: reader.u16()?, bits: reader.u16()? })
    }

    fn layout(&self, start: usize, size: usize) -> std::result::Result<Layout, String> {
        let channels = Channels::new(self.channels).ok_or_else(|| format!("{} channels", self.channels))?;
        if self.rate == 0 {
            return Err("no samples per second".to_owned());
        }
        let (coding, frames) = match (self.tag, self.bits) {
            (Self::PCM | Self::EXTENSIBLE, 8) => (Coding::Pcm8, size / channels.count()),
            (Self::PCM | Self::EXTENSIBLE, 16) => (Coding::Pcm16, size / channels.count() / 2),
            (Self::IMA_ADPCM, 4) => {
                let block = usize::from(self.block);
                if adpcm::frames(block, channels) == 0 {
                    return Err(format!("blocks of {block} bytes"));
                }
                let last = adpcm::frames(size % block, channels);
                (Coding::Adpcm(block), size / block * adpcm::frames(block, channels) + last)
            }
            (tag, bits) => return Err(format!("format {tag:#x} with {bits} bits is not supported")),
        };
        if frames == 0 {
            return Err("no samples".to_owned());
        }
        let info = SoundInfo { rate: self.rate, channels, frames: frames as u64 };
        Ok(Layout { info, coding, data: start..start + size })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A WAV file with these samples.
    pub(crate) fn wave(tag: u16, channels: u16, rate: u32, block: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        file.extend(tag.to_le_bytes());
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * u32::from(block)).to_le_bytes());
        file.extend(block.to_le_bytes());
        file.extend(bits.to_le_bytes());
        file.extend(b"data");
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(data);
        let size = file.len() as u32 - 8;
        file[4..8].copy_from_slice(&size.to_le_bytes());
        file
    }

    #[test]
    fn plain_and_disguised_files_have_the_same_length() {
        let plain = wave(1, 1, 22050, 2, 16, &[0; 44100]);
        let info = SoundInfo::read(&plain).expect("a WAV file");
        assert_eq!(info, SoundInfo { rate: 22050, channels: Channels::Mono, frames: 22050 });
        assert_eq!((info.duration(), info.milliseconds()), (Duration::from_secs(1), 1000));

        let mut disguised = vec![0xff, 0xf3, 0x60, 0xc4];
        disguised.resize(DISGUISE, 0);
        disguised.extend(&plain);
        assert_eq!(SoundInfo::read(&disguised), Ok(info));
    }

    #[test]
    fn a_frame_counts_once_for_all_channels() {
        let info = SoundInfo::read(&wave(1, 2, 44100, 4, 16, &[0; 400])).expect("a WAV file");
        assert_eq!((info.channels, info.frames), (Channels::Stereo, 100));
        let info = SoundInfo::read(&wave(1, 1, 11025, 1, 8, &[0; 400])).expect("a WAV file");
        assert_eq!((info.channels, info.frames), (Channels::Mono, 400));
    }

    #[test]
    fn other_chunks_are_passed_over() {
        let mut file = wave(1, 1, 22050, 2, 16, &[0; 20]);
        // An odd size is followed by a byte that doesn't count.
        file.splice(12..12, b"LIST\x03\0\0\0abc\0".iter().copied());
        assert_eq!(SoundInfo::read(&file).map(|info| info.frames), Ok(10));
    }

    #[test]
    fn refuses_what_it_cannot_play() {
        for (file, problem) in [
            (wave(1, 6, 48000, 12, 16, &[0; 12]), "WAV, byte 56: 6 channels"),
            (wave(1, 1, 0, 2, 16, &[0; 12]), "WAV, byte 56: no samples per second"),
            (wave(3, 1, 48000, 4, 32, &[0; 12]), "WAV, byte 56: format 0x3 with 32 bits is not supported"),
            (wave(0x11, 2, 44100, 8, 4, &[0; 16]), "WAV, byte 60: blocks of 8 bytes"),
            (wave(1, 1, 22050, 2, 16, &[]), "WAV, byte 44: no samples"),
            (b"OggS".to_vec(), "sound, byte 0: neither a WAV nor an MP3 file"),
        ] {
            assert_eq!(SoundInfo::read(&file).expect_err("not playable").to_string(), problem);
        }
    }

    #[test]
    fn every_cut_gives_an_error() {
        let file = wave(0x11, 1, 44100, 1024, 4, &[7; 1024]);
        assert_eq!(SoundInfo::read(&file).map(|info| info.frames), Ok(2041));
        for length in 0..file.len() {
            assert!(SoundInfo::read(&file[..length]).is_err(), "cut off after {length} bytes");
        }
    }
}
