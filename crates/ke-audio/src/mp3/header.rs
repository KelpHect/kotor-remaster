use crate::file::Channels;

/// The four bytes that every frame of an MP3 file begins with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Header {
    version: Version,
    /// The place of the sample rate in its table.
    rate: u8,
    /// The place of the bit rate in its table.
    bit_rate: u8,
    padded: bool,
    checked: bool,
    mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    Mpeg1,
    Mpeg2,
    /// An addition for low rates that isn't part of the standard.
    Mpeg25,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Stereo,
    Joint { intensity: bool, sides: bool },
    Mono,
}

impl Header {
    /// The header at the beginning of `bytes`, if there is one of layer 3 there.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let &[0xff, kind, rates, mode, ..] = bytes else { return None };
        let version = match kind & 0xf8 {
            0xf8 => Version::Mpeg1,
            0xf0 => Version::Mpeg2,
            0xe0 => Version::Mpeg25,
            _ => return None,
        };
        let this = Self {
            version,
            rate: rates >> 2 & 3,
            bit_rate: rates >> 4,
            padded: rates & 2 != 0,
            checked: kind & 1 == 0,
            mode: match mode >> 6 {
                1 => Mode::Joint { intensity: mode & 0x10 != 0, sides: mode & 0x20 != 0 },
                3 => Mode::Mono,
                _ => Mode::Stereo,
            },
        };
        // Nobody writes the frames of free size that a bit rate of 0 announces.
        let layer_3 = kind >> 1 & 3 == 1;
        (layer_3 && this.rate < 3 && (1..15).contains(&this.bit_rate)).then_some(this)
    }

    /// Frames per second.
    pub fn rate(self) -> u32 {
        let full = [44100, 48000, 32000][usize::from(self.rate)];
        match self.version {
            Version::Mpeg1 => full,
            Version::Mpeg2 => full / 2,
            Version::Mpeg25 => full / 4,
        }
    }

    pub fn channels(self) -> Channels {
        if self.mode == Mode::Mono { Channels::Mono } else { Channels::Stereo }
    }

    /// How many parts of 576 samples the frame has.
    pub fn granules(self) -> usize {
        if self.is_mpeg1() { 2 } else { 1 }
    }

    /// How many samples the frame has for each channel.
    pub fn samples(self) -> usize {
        self.granules() * 576
    }

    /// How many bytes the frame has, with this header.
    pub fn size(self) -> usize {
        const KILOBITS: [[u32; 15]; 2] = [
            [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
            [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
        ];
        let kilobits = KILOBITS[usize::from(!self.is_mpeg1())][usize::from(self.bit_rate)];
        (self.samples() as u32 / 8 * kilobits * 1000 / self.rate()) as usize + usize::from(self.padded)
    }

    /// Where the description of the granules begins in the frame.
    pub fn side_start(self) -> usize {
        if self.checked { 6 } else { 4 }
    }

    /// How many bytes describe the granules.
    pub fn side_size(self) -> usize {
        match (self.is_mpeg1(), self.channels()) {
            (true, Channels::Stereo) => 32,
            (true, Channels::Mono) | (false, Channels::Stereo) => 17,
            (false, Channels::Mono) => 9,
        }
    }

    pub fn is_mpeg1(self) -> bool {
        self.version == Version::Mpeg1
    }

    /// The row of this sample rate in the tables of bands.
    pub fn bands(self) -> usize {
        let rate = usize::from(self.rate);
        match self.version {
            Version::Mpeg25 => rate.saturating_sub(1),
            Version::Mpeg2 => 2 + rate,
            Version::Mpeg1 => 5 + rate,
        }
    }

    /// Whether the channels hold the sum and the difference of left and right.
    pub fn sides(self) -> bool {
        matches!(self.mode, Mode::Joint { sides: true, .. })
    }

    /// Whether the right channel only says how the left one spreads, above a certain band.
    pub fn intensity(self) -> bool {
        matches!(self.mode, Mode::Joint { intensity: true, .. })
    }

    /// Whether frames with these two headers can follow each other in one file.
    pub fn goes_with(self, other: Self) -> bool {
        (self.version, self.rate) == (other.version, other.rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_frames_of_the_games() {
        // Speech: MPEG 1, 32 kHz, mono.
        let speech = Header::read(&[0xff, 0xfb, 0x58, 0xc4]).expect("a header");
        assert_eq!((speech.rate(), speech.channels(), speech.samples()), (32000, Channels::Mono, 1152));
        assert_eq!((speech.size(), speech.side_start(), speech.side_size()), (288, 4, 17));
        // Music of the second game: MPEG 2, 22.05 kHz, joint stereo.
        let music = Header::read(&[0xff, 0xf3, 0x82, 0x64]).expect("a header");
        assert_eq!((music.rate(), music.channels(), music.samples()), (22050, Channels::Stereo, 576));
        assert_eq!((music.size(), music.side_size(), music.sides()), (209, 17, true));
        assert!(!speech.goes_with(music));
    }

    #[test]
    fn refuses_what_only_looks_like_a_header() {
        for bytes in [
            &[0xff, 0xfb, 0x90][..],
            &[0xff, 0xfb, 0x00, 0x00], // free size
            &[0xff, 0xfb, 0xf0, 0x00], // no such bit rate
            &[0xff, 0xfb, 0x9c, 0x00], // no such sample rate
            &[0xff, 0xfd, 0x90, 0x00], // layer 2
            &[0xff, 0xeb, 0x90, 0x00], // no such version
            &[0xfe, 0xfb, 0x90, 0x00],
        ] {
            assert_eq!(Header::read(bytes), None, "{bytes:x?}");
        }
    }
}
