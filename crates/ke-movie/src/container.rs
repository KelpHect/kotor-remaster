use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use ke_formats::{FormatError, Reader};

use crate::Result;

const FORMAT: &str = "BIK";
/// The part of the header that every file has.
const HEADER: usize = 44;
/// What the header adds for each sound track: 4 bytes for the size of a buffer, 4 for the format, 4 for the number.
const TRACK_HEADER: usize = 12;
/// The most sound tracks a file can have.
const MAX_TRACKS: usize = 256;
/// The largest width and height that is accepted. The games' movies end at 1600 x 1200, and this leaves room for those of
/// mods without giving gigabytes to a damaged header.
const MAX_SIDE: u32 = 4096;
/// Set in the format of a sound track that has two channels.
const STEREO: u16 = 0x2000;
/// Set in the format of a sound track that uses the cosine transform.
const COSINE: u16 = 0x1000;
/// Set in the format of a sound track that uses the Fourier transform, whatever [`COSINE`] says (0x30015ab0).
const FOURIER: u16 = 0x8000;
/// Set in the place of a frame that can be decoded without the one before.
const KEY_FRAME: u32 = 1;

/// What the header of a movie says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// Width of the picture in pixels.
    pub width: u32,
    /// Height of the picture in pixels.
    pub height: u32,
    /// How many frames the movie has, at least one.
    pub frames: u32,
    /// How fast they follow each other.
    pub rate: FrameRate,
    /// The sound tracks. The games' movies have one or none.
    pub audio: Vec<AudioTrack>,
}

/// Frames per second, as the fraction `frames / seconds`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate {
    /// How many frames are shown in [`seconds`](Self::seconds).
    pub frames: u32,
    /// The time that takes, in seconds.
    pub seconds: u32,
}

/// The format of a sound track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioTrack {
    /// The number the track was given when the movie was made. The original plays track 0.
    pub id: u32,
    /// Samples per second in each channel.
    pub rate: u32,
    /// 1 or 2.
    pub channels: usize,
}

/// A movie file that is read frame by frame.
#[derive(Debug)]
pub struct Movie<R> {
    source: R,
    info: Info,
    /// Where each frame starts, and the end of the last one. The lowest bit isn't part of the place, see [`KEY_FRAME`].
    index: Vec<u32>,
    /// The frame that was read last.
    frame: Vec<u8>,
}

/// The compressed data of one frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    tracks: &'a [AudioTrack],
    bytes: &'a [u8],
}

/// The compressed sound that a frame has for one track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioPacket<'a> {
    /// How many samples it holds for each channel.
    pub samples: usize,
    pub(crate) blocks: &'a [u8],
}

impl Info {
    /// How long the movie takes, if its last frame stays on as long as the others.
    pub fn duration(&self) -> Duration {
        self.rate.start_of(self.frames)
    }

    /// When the movie is over for the games: as soon as the turn of its last frame comes. Neither of them shows that frame
    /// (K1 0x00404c80, K2 0x0040d6f0).
    ///
    /// A clock that counts the samples of the sound always gets here, but not always to [`duration`](Self::duration): the
    /// sound can be some microseconds shorter than the pictures.
    pub fn end(&self) -> Duration {
        self.rate.start_of(self.frames - 1)
    }
}

impl FrameRate {
    const NANOS: u128 = 1_000_000_000;

    /// When frame number `frame` comes on, counted from 0.
    pub fn start_of(self, frame: u32) -> Duration {
        let nanos = (u128::from(frame) * u128::from(self.seconds) * Self::NANOS).div_ceil(self.frames.into());
        Duration::new((nanos / Self::NANOS) as u64, (nanos % Self::NANOS) as u32)
    }

    /// The number of the frame that is on at `time`, as if the movie never ended.
    pub fn frame_at(self, time: Duration) -> u64 {
        let frame = time.as_nanos() * u128::from(self.frames) / (u128::from(self.seconds) * Self::NANOS);
        frame.try_into().unwrap_or(u64::MAX)
    }
}

impl Movie<File> {
    /// Opens the movie at `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read, is damaged, cut off, or not a movie this crate can decode.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::new(File::open(path)?)
    }
}

impl<R: Read + Seek> Movie<R> {
    /// Reads the header and the places of the frames.
    ///
    /// # Errors
    ///
    /// Fails when `source` does, or when it isn't a whole movie that this crate can decode.
    pub fn new(mut source: R) -> Result<Self> {
        let length = source.seek(SeekFrom::End(0))?;
        source.rewind()?;
        let mut head = Vec::new();
        append(&mut source, &mut head, HEADER, length)?;
        let mut reader = Reader::new(FORMAT, &head);
        match &reader.array()? {
            b"BIKi" => {}
            [b'B', b'I', b'K', revision] => {
                let revision = char::from(*revision).escape_default();
                return Err(refuse(3, format!("revision {revision} isn't supported, only i")));
            }
            _ => return Err(refuse(0, "not a Bink movie")),
        }
        let [_size, frames, _largest, _frames] = [reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?];
        if frames == 0 {
            return Err(refuse(8, "the movie has no frames"));
        }
        let [width, height] = [reader.u32()?, reader.u32()?];
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(refuse(20, format!("a picture can't have {width} x {height} pixels")));
        }
        let rate = FrameRate { frames: reader.u32()?, seconds: reader.u32()? };
        if rate.frames == 0 || rate.seconds == 0 {
            return Err(refuse(28, format!("a frame rate can't be {} / {}", rate.frames, rate.seconds)));
        }
        let flags = reader.u32()?;
        if flags != 0 {
            return Err(refuse(36, format!("the picture format {flags:#x} isn't supported")));
        }
        let tracks = reader.u32()? as usize;
        if tracks > MAX_TRACKS {
            return Err(refuse(40, format!("a movie can't have {tracks} sound tracks")));
        }

        append(&mut source, &mut head, tracks * TRACK_HEADER, length)?;
        // The size of the buffer that the original needs for each track comes first.
        let formats = Reader::new(FORMAT, &head).at(HEADER + 4 * tracks)?;
        let audio = track_formats(formats, tracks)?;

        let start = head.len();
        append(&mut source, &mut head, (frames as usize).saturating_add(1).saturating_mul(4), length)?;
        let (index, _) = head[start..].as_chunks();
        let index: Vec<u32> = index.iter().map(|entry| u32::from_le_bytes(*entry)).collect();
        let mut end = head.len();
        for (frame, entry) in index.iter().enumerate() {
            let place = (entry & !KEY_FRAME) as usize;
            if place < end || place as u64 > length {
                let problem = format!("frame {frame} can't start at byte {place} of {length}, after byte {end}");
                return Err(refuse(start + 4 * frame, problem));
            }
            end = place;
        }
        let largest = index.windows(2).map(|ends| ends[1] - (ends[0] & !KEY_FRAME)).max().unwrap_or_default();
        let info = Info { width, height, frames, rate, audio };
        Ok(Self { source, info, index, frame: Vec::with_capacity(largest as usize) })
    }

    /// What the header says.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Whether frame number `frame` can be decoded without those before it. In the games' movies only the first can.
    pub fn is_key_frame(&self, frame: u32) -> bool {
        self.entry(frame).is_some_and(|(entry, _)| entry & KEY_FRAME != 0)
    }

    /// Reads frame number `frame`. Doesn't allocate.
    ///
    /// # Errors
    ///
    /// Fails when the movie has no such frame, the source fails, or the sizes in the frame can't be right.
    pub fn read(&mut self, frame: u32) -> Result<Frame<'_>> {
        let Some((start, end)) = self.entry(frame) else {
            return Err(refuse(8, format!("frame {frame} of {} was asked for", self.info.frames)));
        };
        let (start, end) = (start & !KEY_FRAME, end & !KEY_FRAME);
        // `new` made sure that the frames are in order and end with the file.
        self.frame.resize((end - start) as usize, 0);
        self.source.seek(SeekFrom::Start(start.into()))?;
        self.source.read_exact(&mut self.frame)?;
        let frame = Frame { tracks: &self.info.audio, bytes: &self.frame };
        frame.check(start as usize)?;
        Ok(frame)
    }

    /// The index entries of a frame and of its end.
    fn entry(&self, frame: u32) -> Option<(u32, u32)> {
        let frame = frame as usize;
        Some((*self.index.get(frame)?, *self.index.get(frame + 1)?))
    }
}

impl<'a> Frame<'a> {
    /// The compressed picture.
    pub fn video(&self) -> &'a [u8] {
        let mut rest = self.bytes;
        for _ in self.tracks {
            (_, rest) = split_track(rest).unwrap_or_default();
        }
        rest
    }

    /// The compressed sound of the track at place `track` in [`Info::audio`]. Many frames have none, because the sound comes
    /// in larger pieces than the pictures.
    pub fn audio(&self, track: usize) -> Option<AudioPacket<'a>> {
        let channels = self.tracks.get(track)?.channels;
        let mut rest = self.bytes;
        for _ in 0..track {
            (_, rest) = split_track(rest)?;
        }
        let (size, blocks) = split_track(rest)?.0.split_first_chunk()?;
        // The size is that of 16-bit samples, which the original makes.
        Some(AudioPacket { samples: u32::from_le_bytes(*size) as usize / (2 * channels), blocks })
    }

    /// Makes sure that the parts of the frame, which starts at byte `start` of the file, lie inside it.
    fn check(&self, start: usize) -> Result<()> {
        let mut rest = self.bytes;
        for track in self.tracks {
            let place = start + self.bytes.len() - rest.len();
            let Some((sound, after)) = split_track(rest) else {
                return Err(refuse(place, format!("the sound of track {} doesn't fit into its frame", track.id)));
            };
            if (1..4).contains(&sound.len()) {
                return Err(refuse(place, format!("the sound of track {} has no size", track.id)));
            }
            rest = after;
        }
        Ok(())
    }
}

/// Splits a frame after its first sound track. `None` when it ends before.
fn split_track(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (size, rest) = bytes.split_first_chunk()?;
    rest.split_at_checked(u32::from_le_bytes(*size) as usize)
}

/// Reads the formats of all tracks and then their numbers.
fn track_formats(mut formats: Reader<'_>, tracks: usize) -> Result<Vec<AudioTrack>> {
    let mut numbers = formats.at(formats.offset() + 4 * tracks)?;
    let mut audio = Vec::with_capacity(tracks);
    for _ in 0..tracks {
        let start = formats.offset();
        let [rate, flags] = [formats.u16()?, formats.u16()?];
        if rate == 0 {
            return Err(refuse(start, "a sound track can't have 0 samples per second"));
        }
        if flags & (COSINE | FOURIER) != COSINE {
            return Err(refuse(start + 2, format!("the sound format {flags:#x} isn't supported")));
        }
        let channels = if flags & STEREO != 0 { 2 } else { 1 };
        audio.push(AudioTrack { id: numbers.u32()?, rate: rate.into(), channels });
    }
    Ok(audio)
}

/// Reads the next `count` bytes behind those in `head`, which came from the start of a file of `length` bytes.
fn append(source: &mut impl Read, head: &mut Vec<u8>, count: usize, length: u64) -> Result<()> {
    let start = head.len();
    let left = length.saturating_sub(start as u64);
    if count as u64 > left {
        return Err(refuse(start, format!("the header needs {count} more bytes, {left} are left")));
    }
    head.resize(start + count, 0);
    Ok(source.read_exact(&mut head[start..])?)
}

fn refuse(offset: usize, problem: impl Into<std::borrow::Cow<'static, str>>) -> crate::MovieError {
    FormatError { format: FORMAT, offset, problem: problem.into() }.into()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::testing::FileStream;

    const NTSC: FrameRate = FrameRate { frames: 2997, seconds: 100 };

    /// Two sound tracks and three frames, whose parts say what they are.
    fn file() -> Vec<u8> {
        let sound = |samples: u32, text: &str| [&samples.to_le_bytes(), text.as_bytes()].concat();
        FileStream {
            width: 640,
            height: 272,
            rate: (2997, 100),
            tracks: vec![(44100, 0x7000, 0), (22050, 0x5000, 9)],
            frames: vec![
                (vec![sound(4000, "first"), sound(500, "other")], b"picture #0".to_vec()),
                (vec![sound(400, "second"), Vec::new()], b"picture #1".to_vec()),
                (vec![Vec::new(), Vec::new()], b"picture #2".to_vec()),
            ],
        }
        .finish()
    }

    fn open(file: &[u8]) -> Result<Movie<Cursor<&[u8]>>> {
        Movie::new(Cursor::new(file))
    }

    #[test]
    fn the_header_says_everything_about_the_movie() {
        let movie = open(&file()).expect("a whole movie").info().clone();
        let audio =
            vec![AudioTrack { id: 0, rate: 44100, channels: 2 }, AudioTrack { id: 9, rate: 22050, channels: 1 }];
        assert_eq!(movie, Info { width: 640, height: 272, frames: 3, rate: NTSC, audio });
        assert_eq!(movie.duration(), Duration::from_nanos(100_100_101));
        assert_eq!(movie.end(), NTSC.start_of(2));
    }

    #[test]
    fn frames_have_their_sound_and_picture() {
        let file = file();
        let mut movie = open(&file).expect("a whole movie");
        assert_eq!([0, 1, 2, 3].map(|frame| movie.is_key_frame(frame)), [true, false, false, false]);
        for (number, picture, sound, other) in [
            (2, "picture #2", None, None),
            (0, "picture #0", Some((1000, "first")), Some((250, "other"))),
            (1, "picture #1", Some((100, "second")), None),
        ] {
            let packet = |(samples, blocks): (usize, &'static str)| AudioPacket { samples, blocks: blocks.as_bytes() };
            let frame = movie.read(number).expect("a whole frame");
            assert_eq!(frame.video(), picture.as_bytes());
            assert_eq!([frame.audio(0), frame.audio(1), frame.audio(2)], [sound.map(packet), other.map(packet), None]);
        }
        assert!(movie.read(3).is_err());
    }

    #[test]
    fn times_and_frames_fit_together() {
        for (frames, seconds) in [(2997, 100), (10_000_000, 333_333), (30, 1), (198_225, 6614), (1, 7)] {
            let rate = FrameRate { frames, seconds };
            for frame in (0..200).chain([10_800, 4_000_000_000]) {
                let start = rate.start_of(frame);
                assert_eq!(rate.frame_at(start), frame.into(), "{rate:?}");
                let before = start.checked_sub(Duration::from_nanos(1));
                assert_eq!(before.map(|time| rate.frame_at(time) + 1), (frame > 0).then_some(frame.into()), "{rate:?}");
            }
        }
        assert_eq!(FrameRate { frames: u32::MAX, seconds: 1 }.frame_at(Duration::MAX), u64::MAX);
    }

    #[test]
    fn headers_that_cannot_be_right_are_errors() {
        let whole = file();
        for (offset, value, problem) in [
            (0, u32::from_le_bytes(*b"BIKh"), "BIK, byte 3: revision h isn't supported, only i"),
            (0, u32::from_le_bytes(*b"RIFF"), "BIK, byte 0: not a Bink movie"),
            (8, 0, "BIK, byte 8: the movie has no frames"),
            (8, u32::MAX, "BIK, byte 68: the header needs 17179869184 more bytes, 98 are left"),
            (20, 0, "BIK, byte 20: a picture can't have 0 x 272 pixels"),
            (24, 70_000, "BIK, byte 20: a picture can't have 640 x 70000 pixels"),
            (28, 0, "BIK, byte 28: a frame rate can't be 0 / 100"),
            (32, 0, "BIK, byte 28: a frame rate can't be 2997 / 0"),
            (36, 0x10_0000, "BIK, byte 36: the picture format 0x100000 isn't supported"),
            (40, 257, "BIK, byte 40: a movie can't have 257 sound tracks"),
            (52, 0x7000_0000, "BIK, byte 52: a sound track can't have 0 samples per second"),
            (56, 0x4000_ac44, "BIK, byte 58: the sound format 0x4000 isn't supported"),
            (72, 80, "BIK, byte 72: frame 1 can't start at byte 80 of 166, after byte 84"),
            (80, 214, "BIK, byte 80: frame 3 can't start at byte 214 of 166, after byte 148"),
        ] {
            let mut file = whole.clone();
            file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(open(&file).expect_err("a damaged header").to_string(), problem);
        }
    }

    #[test]
    fn sound_that_leaves_its_frame_is_an_error() {
        let whole = file();
        for (offset, value, problem) in [
            (84, 200, "BIK, byte 84: the sound of track 0 doesn't fit into its frame"),
            (84, 3, "BIK, byte 84: the sound of track 0 has no size"),
            (97, u32::MAX, "BIK, byte 97: the sound of track 9 doesn't fit into its frame"),
        ] {
            let mut file = whole.clone();
            file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            let mut movie = open(&file).expect("the header is whole");
            assert_eq!(movie.read(0).expect_err("a damaged frame").to_string(), problem);
        }
    }

    #[test]
    fn a_cut_off_file_is_an_error() {
        let whole = file();
        for length in 0..whole.len() {
            assert!(open(&whole[..length]).is_err(), "{length} bytes");
        }
        assert!(open(&[&whole, &b"more"[..]].concat()).is_ok(), "bytes behind the last frame don't matter");
    }
}
