use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::echo::{Echo, Echoes};
use crate::head::Head;
use crate::ring::Ring;

/// Frames per second of what is mixed.
pub const RATE: u32 = 48_000;

/// The voice of movies, whose feed somebody else fills.
const MOVIE: u8 = 0;

/// The fastest playing speed, in frames per second.
pub(crate) const TOP_RATE: u32 = 4 * RATE;

/// Frames in which a voice changes to a new level, so that no step is heard: 10 ms.
const RAMP: u32 = RATE / 100;

/// Decoded frames that wait for the mixer in each voice: more than 300 ms of any file of the games.
const FEED: usize = 1 << 14;

/// Frames that are mixed in one go, and the most frames of a sound that they can need.
const BLOCK: usize = 256;
const BLOCK_SOURCE: usize = BLOCK * (TOP_RATE / RATE) as usize + 4;

/// How loud a voice is heard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Level {
    /// In the left and right ear, where 1 is as recorded.
    pub ears: [f32; 2],
    /// In the echo of the room.
    pub room: f32,
    /// Where it comes from, for headphones: how far to the right, up and ahead. Then `ears` is what both hear before that.
    pub toward: Option<[f32; 3]>,
}

impl Level {
    pub const SILENT: Self = Self { ears: [0.0; 2], room: 0.0, toward: None };
}

/// What the mixer is asked to do before its next block.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    /// Plays what is in the feed of a voice, at this many frames per second.
    Start(u8, u32, Level),
    Level(u8, Level),
    Rate(u8, u32),
    /// Lets a voice stand still, or go on from the same place.
    Pause(u8),
    Resume(u8),
    /// Ends a voice.
    Stop(u8),
    /// The room whose echo is heard.
    Room(u8, Echoes),
}

impl Command {
    const WORDS: usize = 4;

    fn pack(self) -> [u64; Self::WORDS] {
        let (kind, voice, rate, level) = match self {
            Self::Start(voice, rate, level) => (0, voice, rate, level),
            Self::Level(voice, level) => (1, voice, 0, level),
            Self::Rate(voice, rate) => (2, voice, rate, Level::SILENT),
            Self::Pause(voice) => (3, voice, 0, Level::SILENT),
            Self::Resume(voice) => (4, voice, 0, Level::SILENT),
            Self::Stop(voice) => (5, voice, 0, Level::SILENT),
            Self::Room(room, Echoes::Original) => (6, room, 0, Level::SILENT),
            Self::Room(room, Echoes::Rich) => (7, room, 0, Level::SILENT),
        };
        let [right, up, ahead] = level.toward.unwrap_or_default();
        let head = kind | u64::from(voice) << 8 | u64::from(level.toward.is_some()) << 16 | u64::from(rate) << 32;
        [head, pack(level.ears), pack([level.room, right]), pack([up, ahead])]
    }

    fn unpack([head, ears, room, direction]: [u64; Self::WORDS]) -> Self {
        let (voice, rate) = ((head >> 8) as u8, (head >> 32) as u32);
        let ([room, right], [up, ahead]) = (unpack(room), unpack(direction));
        let toward = (head >> 16 & 1 != 0).then_some([right, up, ahead]);
        let level = Level { ears: unpack(ears), room, toward };
        match head & 255 {
            0 => Self::Start(voice, rate, level),
            1 => Self::Level(voice, level),
            2 => Self::Rate(voice, rate),
            3 => Self::Pause(voice),
            4 => Self::Resume(voice),
            6 => Self::Room(voice, Echoes::Original),
            7 => Self::Room(voice, Echoes::Rich),
            _ => Self::Stop(voice),
        }
    }
}

fn pack([left, right]: [f32; 2]) -> u64 {
    u64::from(left.to_bits()) | u64::from(right.to_bits()) << 32
}

fn unpack(word: u64) -> [f32; 2] {
    [f32::from_bits(word as u32), f32::from_bits((word >> 32) as u32)]
}

/// The decoded frames of a voice that wait to be mixed.
#[derive(Debug)]
struct Feed {
    frames: Ring,
    /// Nothing comes after what is in it.
    is_complete: AtomicBool,
    /// Set when the desk takes the voice, and cleared by the mixer when the voice is silent.
    is_taken: AtomicBool,
}

impl Feed {
    /// Prepares the feed of a silent voice for another sound. Returns false when the voice isn't silent.
    fn take(&self) -> bool {
        let is_silent = !self.is_taken.load(Ordering::Acquire);
        if is_silent {
            self.is_complete.store(false, Ordering::Relaxed);
            self.is_taken.store(true, Ordering::Relaxed);
        }
        is_silent
    }
}

/// What the two sides have in common.
#[derive(Debug)]
struct Shared {
    commands: Ring,
    feeds: Box<[Feed]>,
    /// How many frames were ever mixed.
    mixed: AtomicU64,
    /// How often a voice had to wait for its feed.
    starved: AtomicU64,
}

/// A mixer for this many sounds and a movie, and the desk that tells it what to play.
pub(crate) fn mixer(voices: usize) -> (Desk, Mixer) {
    let feed =
        || Feed { frames: Ring::new(FEED), is_complete: AtomicBool::new(false), is_taken: AtomicBool::new(false) };
    let voices = 1 + voices;
    assert!(voices <= 256, "a voice has a number of one byte");
    let shared = Arc::new(Shared {
        commands: Ring::new(1 << 12),
        feeds: std::iter::repeat_with(feed).take(voices).collect(),
        mixed: AtomicU64::new(0),
        starved: AtomicU64::new(0),
    });
    let desk = Desk { shared: shared.clone(), unsent: VecDeque::new() };
    let voices = vec![Voice::SILENT; voices].into();
    (desk, Mixer { shared, voices, source: Box::new([[0.0; 2]; BLOCK_SOURCE]), echo: Echo::new() })
}

/// The side of the mixer that decides what plays. It never waits for the other side.
#[derive(Debug)]
pub(crate) struct Desk {
    shared: Arc<Shared>,
    /// Commands for which there was no room yet.
    unsent: VecDeque<Command>,
}

impl Desk {
    /// Takes a silent voice, whose feed can be filled then.
    pub fn take_voice(&mut self) -> Option<u8> {
        let mut others = 1..self.shared.feeds.len();
        let voice = others.find(|voice| self.shared.feeds[*voice].take())?;
        Some(voice as u8)
    }

    /// The feed for the sound of movies.
    pub fn movie(&self) -> MovieFeed {
        MovieFeed { shared: self.shared.clone(), start: None }
    }

    /// Plays what comes through the feed of the movie, at this many frames per second.
    pub fn start_movie(&mut self, rate: u32, volume: f32) {
        self.start(MOVIE, rate, Level { ears: [volume; 2], ..Level::SILENT });
    }

    /// Changes how loud the movie is.
    pub fn set_movie_volume(&mut self, volume: f32) {
        self.set_level(MOVIE, Level { ears: [volume; 2], ..Level::SILENT });
    }

    /// Ends the sound of the movie.
    pub fn stop_movie(&mut self) {
        self.stop(MOVIE);
    }

    /// Whether the voice is still taken. It isn't any more when its sound is over.
    pub fn is_taken(&self, voice: u8) -> bool {
        self.feed(voice).is_taken.load(Ordering::Acquire)
    }

    /// For how many more frames there is room in the feed of a voice.
    pub fn room(&self, voice: u8) -> usize {
        self.feed(voice).frames.room()
    }

    /// Adds frames to the feed of a voice.
    pub fn feed_frames(&mut self, voice: u8, frames: &[[f32; 2]]) {
        self.feed(voice).frames.write(frames.iter().copied().map(pack));
    }

    /// Says that nothing comes after what the feed of a voice holds.
    pub fn complete(&mut self, voice: u8) {
        self.feed(voice).is_complete.store(true, Ordering::Release);
    }

    /// Plays what is in the feed of a voice.
    pub fn start(&mut self, voice: u8, rate: u32, level: Level) {
        self.send(Command::Start(voice, rate.clamp(1, TOP_RATE), level));
    }

    /// Changes how loud a voice is.
    pub fn set_level(&mut self, voice: u8, level: Level) {
        self.send(Command::Level(voice, level));
    }

    /// Changes how fast a voice plays, in frames of its sound per second.
    pub fn set_rate(&mut self, voice: u8, rate: u32) {
        self.send(Command::Rate(voice, rate.clamp(1, TOP_RATE)));
    }

    /// Lets a voice stand still.
    pub fn pause(&mut self, voice: u8) {
        self.send(Command::Pause(voice));
    }

    /// Lets a voice go on from where it stood still.
    pub fn resume(&mut self, voice: u8) {
        self.send(Command::Resume(voice));
    }

    /// Ends a voice.
    pub fn stop(&mut self, voice: u8) {
        self.send(Command::Stop(voice));
    }

    /// Goes to a room, which is a row of `soundeax.2da` from 1 to 22, or 0 for one without an echo.
    pub fn enter_room(&mut self, room: u8, echoes: Echoes) {
        self.send(Command::Room(room, echoes));
    }

    /// How many frames were ever mixed.
    pub fn mixed(&self) -> u64 {
        self.shared.mixed.load(Ordering::Relaxed)
    }

    /// How often a voice had to wait because its feed was empty.
    pub fn starved(&self) -> u64 {
        self.shared.starved.load(Ordering::Relaxed)
    }

    /// Sends the commands for which there was no room before.
    pub fn flush(&mut self) {
        while let Some(command) = self.unsent.front()
            && self.shared.commands.room() >= Command::WORDS
        {
            self.shared.commands.write(command.pack());
            self.unsent.pop_front();
        }
    }

    fn send(&mut self, command: Command) {
        self.unsent.push_back(command);
        self.flush();
    }

    fn feed(&self, voice: u8) -> &Feed {
        &self.shared.feeds[usize::from(voice)]
    }
}

/// The way of a movie's sound to the mixer, for a thread that has nothing to do with the desk.
#[derive(Clone, Debug)]
pub(crate) struct MovieFeed {
    shared: Arc<Shared>,
    /// How many frames had ever gone through the feed before the first of this movie. `None` until there is one.
    start: Option<usize>,
}

impl MovieFeed {
    /// For how many frames there is room now. There is none as long as the movie before is still heard.
    pub fn room(&self) -> usize {
        let feed = self.feed();
        if self.start.is_none() && feed.is_taken.load(Ordering::Acquire) { 0 } else { feed.frames.room() }
    }

    /// Adds as many frames as there is room for, and returns whether they were the first ones.
    pub fn write(&mut self, frames: &[[f32; 2]]) -> bool {
        let feed = &self.shared.feeds[usize::from(MOVIE)];
        let is_first = self.start.is_none();
        if is_first {
            if !feed.take() {
                return false;
            }
            self.start = Some(feed.frames.skipped());
        }
        feed.frames.write(frames.iter().copied().map(pack));
        is_first
    }

    /// What tells this movie from all others, once it has begun.
    pub fn id(&self) -> Option<usize> {
        self.start
    }

    /// Says that nothing comes after the last frames.
    pub fn complete(&self) {
        if self.start.is_some() {
            self.feed().is_complete.store(true, Ordering::Release);
        }
    }

    /// How many frames of the movie were heard by now.
    pub fn played(&self) -> usize {
        self.start.map_or(0, |start| self.feed().frames.skipped().wrapping_sub(start))
    }

    fn feed(&self) -> &Feed {
        &self.shared.feeds[usize::from(MOVIE)]
    }
}

/// Turns the sounds of all voices into one.
///
/// It runs on the thread of the sound device: it takes no lock, allocates nothing and reads no file. The same commands
/// and frames always give the same result, however the time is divided into blocks.
#[derive(Debug)]
pub struct Mixer {
    shared: Arc<Shared>,
    voices: Box<[Voice]>,
    /// Frames of the voice that is being mixed.
    source: Box<[[f32; 2]; BLOCK_SOURCE]>,
    echo: Echo,
}

impl Mixer {
    /// Fills `out` with the next frames, left and right, at [`RATE`].
    pub fn mix(&mut self, out: &mut [[f32; 2]]) {
        while self.shared.commands.len() >= Command::WORDS {
            let command = Command::unpack(std::array::from_fn(|word| self.shared.commands.get(word)));
            self.shared.commands.skip(Command::WORDS);
            self.obey(command);
        }
        for block in out.chunks_mut(BLOCK) {
            block.fill([0.0; 2]);
            let mut in_room = [0.0; BLOCK];
            let in_room = &mut in_room[..block.len()];
            for (voice, feed) in self.voices.iter_mut().zip(&*self.shared.feeds) {
                if voice.state == State::Silent {
                    continue;
                }
                if !voice.mix(feed, &mut self.source, block, in_room) {
                    self.shared.starved.fetch_add(1, Ordering::Relaxed);
                }
                if voice.state == State::Silent {
                    feed.frames.skip(feed.frames.len());
                    feed.is_taken.store(false, Ordering::Release);
                }
            }
            self.echo.mix(in_room, block);
            for sample in block.as_flattened_mut() {
                *sample = sample.clamp(-1.0, 1.0);
            }
        }
        self.shared.mixed.fetch_add(out.len() as u64, Ordering::Relaxed);
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Start(voice, rate, level) => {
                let voice = &mut self.voices[usize::from(voice)];
                *voice = Voice { rate, from: level, level, state: State::Playing, ..Voice::SILENT };
                if let Some(toward) = level.toward {
                    voice.head.face(toward);
                }
            }
            Command::Level(voice, level) => self.voices[usize::from(voice)].change(|voice| voice.level = level),
            Command::Rate(voice, rate) => self.voices[usize::from(voice)].rate = rate,
            Command::Pause(voice) => self.voices[usize::from(voice)].turn(State::Pausing),
            Command::Resume(voice) => self.voices[usize::from(voice)].turn(State::Playing),
            Command::Stop(voice) => self.voices[usize::from(voice)].turn(State::Stopping),
            Command::Room(room, echoes) => self.echo.enter(room, echoes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The voice is free.
    Silent,
    Playing,
    /// It gets silent and then stands still.
    Pausing,
    /// It gets silent and is free then.
    Stopping,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    state: State,
    /// Frames of the sound per second.
    rate: u32,
    /// How far it is on the way to the next frame of the sound, in parts of [`RATE`].
    phase: u32,
    /// How loud it was when the level last changed, and how many frames ago that was.
    from: Level,
    since: u32,
    level: Level,
    /// Used when the level says where the sound comes from.
    head: Head,
}

impl Voice {
    const SILENT: Self = Self {
        state: State::Silent,
        rate: RATE,
        phase: 0,
        from: Level::SILENT,
        since: RAMP,
        level: Level::SILENT,
        head: Head::SILENT,
    };

    fn turn(&mut self, state: State) {
        if self.state != State::Silent && self.state != State::Stopping {
            self.change(|voice| voice.state = state);
        }
    }

    /// Changes what decides the level, and begins a ramp from the present one.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let (now, share, was_placed) = (self.heard(0), self.share(0), self.level.toward.is_some());
        change(self);
        (self.from, self.since) = (now, 0);
        match self.level.toward {
            Some(toward) if was_placed => self.head.turn(toward, share),
            Some(toward) => self.head.face(toward),
            None => {}
        }
    }

    /// How much of the last change is done after this many more frames.
    fn share(&self, frames: u32) -> f32 {
        (self.since + frames).min(RAMP) as f32 / RAMP as f32
    }

    /// How loud it is after this many more frames.
    fn heard(&self, frames: u32) -> Level {
        let target = if self.state == State::Playing { self.level } else { Level::SILENT };
        let share = self.share(frames);
        let blend = |from: f32, to: f32| from + (to - from) * share;
        Level {
            ears: std::array::from_fn(|ear| blend(self.from.ears[ear], target.ears[ear])),
            room: blend(self.from.room, target.room),
            toward: None,
        }
    }

    /// Adds the next frames to a block and to what the room hears. Returns whether the feed had enough for it.
    fn mix(
        &mut self,
        feed: &Feed,
        source: &mut [[f32; 2]; BLOCK_SOURCE],
        out: &mut [[f32; 2]],
        in_room: &mut [f32],
    ) -> bool {
        // What fades out plays until it is silent.
        let wanted = if self.state == State::Playing { out.len() } else { out.len().min((RAMP - self.since) as usize) };

        // Read in this order, so that what is complete is also all there.
        let is_complete = feed.is_complete.load(Ordering::Acquire);
        let available = feed.frames.len() as u64;
        // Each frame is heard on its way to the next one, and the last one of all stays as it is.
        let usable = if is_complete { available } else { available.saturating_sub(1) };
        let (rate, one) = (u64::from(self.rate), u64::from(RATE));
        let end = (usable * one).saturating_sub(self.phase.into()).div_ceil(rate);
        let frames = wanted.min(end as usize);
        let place = u64::from(self.phase) + rate * frames as u64;

        let is_steady = self.since == RAMP;
        let level = self.heard(0);
        if frames > 0 && !(is_steady && level == Level::SILENT) {
            let count = available.min(place / one + 2) as usize;
            for (frame, word) in source.iter_mut().zip(feed.frames.oldest(count)) {
                *frame = unpack(word);
            }
            source[count] = source[count - 1];
            let mut heard = [[0.0; 2]; BLOCK];
            let heard = &mut heard[..frames];
            self.stretch(source, heard);
            let level_at = |voice: &Self, index: usize| if is_steady { level } else { voice.heard(index as u32) };
            for (index, (in_room, frame)) in in_room.iter_mut().zip(&*heard).enumerate() {
                *in_room += (frame[0] + frame[1]) / 2.0 * level_at(self, index).room;
            }
            if self.level.toward.is_some() {
                let since = self.since;
                self.head.listen(heard, |index| (since + index as u32).min(RAMP) as f32 / RAMP as f32);
            }
            for (index, (out, frame)) in out.iter_mut().zip(heard).enumerate() {
                let ears = level_at(self, index).ears;
                *out = [out[0] + frame[0] * ears[0], out[1] + frame[1] * ears[1]];
            }
        }
        self.phase = (place % one) as u32;
        self.since = (self.since + frames as u32).min(RAMP);
        feed.frames.skip(available.min(place / one) as usize);

        let is_enough = frames == wanted;
        let is_over = match self.state {
            State::Stopping => !is_enough || self.since == RAMP,
            _ => !is_enough && is_complete,
        };
        if is_over {
            self.state = State::Silent;
        }
        is_enough || is_over
    }

    /// Brings the frames of the sound to the rate of the mixer.
    fn stretch(&self, source: &[[f32; 2]; BLOCK_SOURCE], out: &mut [[f32; 2]]) {
        let (step, rest) = ((self.rate / RATE) as usize, self.rate % RATE);
        let (mut whole, mut part) = (0, self.phase);
        for frame in out {
            let share = part as f32 / RATE as f32;
            let (this, next) = (source[whole], source[whole + 1]);
            *frame = [this[0] + (next[0] - this[0]) * share, this[1] + (next[1] - this[1]) * share];
            let carry = part + rest >= RATE;
            part = part + rest - if carry { RATE } else { 0 };
            whole += step + usize::from(carry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Level = Level { ears: [1.0; 2], ..Level::SILENT };

    /// A voice with this sound in its feed that begins with the next block.
    fn play(desk: &mut Desk, rate: u32, level: Level, sound: &[f32]) -> u8 {
        let voice = desk.take_voice().expect("a free voice");
        desk.feed_frames(voice, &sound.iter().map(|sample| [*sample; 2]).collect::<Vec<_>>());
        desk.complete(voice);
        desk.start(voice, rate, level);
        voice
    }

    fn mix(mixer: &mut Mixer, frames: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[f32::NAN; 2]; frames];
        mixer.mix(&mut out);
        out
    }

    fn left(frames: &[[f32; 2]]) -> Vec<f32> {
        frames.iter().map(|[left, _]| *left).collect()
    }

    /// A wave that never repeats, so that every mistake in time shows.
    fn noise(frames: usize) -> Vec<f32> {
        let mut state = 7_u32;
        let mut next = || {
            state = state.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
            (state >> 16) as f32 / 131_072.0 - 0.25
        };
        (0..frames).map(|_| next()).collect()
    }

    #[test]
    fn plays_a_sound_once_and_frees_its_voice() {
        let (mut desk, mut mixer) = mixer(64);
        let sound = noise(1000);
        let voice = play(&mut desk, RATE, Level { ears: [1.0, 0.5], ..Level::SILENT }, &sound);
        let out = mix(&mut mixer, 1000);
        assert_eq!(left(&out), sound);
        assert!(out.iter().all(|[left, right]| *right == left * 0.5));
        assert_eq!(mix(&mut mixer, 10), [[0.0; 2]; 10]);
        assert!(!desk.is_taken(voice));
        assert_eq!((desk.mixed(), desk.starved()), (1010, 0));
    }

    #[test]
    fn slower_files_are_blended_between_their_frames() {
        let (mut desk, mut mixer) = mixer(64);
        play(&mut desk, RATE / 4, FULL, &[0.0, 0.4, -0.4]);
        let expected = [0.0, 0.1, 0.2, 0.3, 0.4, 0.2, 0.0, -0.2, -0.4, -0.4, -0.4, -0.4, 0.0, 0.0];
        for (sample, expected) in left(&mix(&mut mixer, 14)).into_iter().zip(expected) {
            assert!((sample - expected).abs() < 1e-6, "{sample} instead of {expected}");
        }
    }

    #[test]
    fn length_and_pitch_are_exact_at_every_rate() {
        for rate in [8000, 11025, 22050, 32000, 44100, 48000, 57330, TOP_RATE] {
            let (mut desk, mut mixer) = mixer(64);
            let sound = noise(5000);
            play(&mut desk, rate, FULL, &sound);
            let length = (5000 * u64::from(RATE)).div_ceil(rate.into()) as usize;
            let out = left(&mix(&mut mixer, length + 1000));
            for (time, sample) in out[..length].iter().enumerate() {
                let place = time as f64 * f64::from(rate) / f64::from(RATE);
                let (this, next) = (place as usize, (place as usize + 1).min(4999));
                let expected = f64::from(sound[this]) + f64::from(sound[next] - sound[this]) * place.fract();
                assert!((f64::from(*sample) - expected).abs() < 1e-5, "frame {time} at {rate}");
            }
            assert!(out[length..].iter().all(|sample| *sample == 0.0), "it is over at {rate}");
        }
    }

    #[test]
    fn levels_change_in_a_straight_line_of_ten_milliseconds() {
        let (mut desk, mut mixer) = mixer(64);
        let voice = play(&mut desk, RATE, FULL, &[0.5; 4000]);
        assert_eq!(left(&mix(&mut mixer, 10)), [0.5; 10], "a sound begins with its full level");
        desk.set_level(voice, Level::SILENT);
        let out = left(&mix(&mut mixer, 600));
        for (time, sample) in out.iter().enumerate() {
            let expected = 0.5 * (1.0 - time.min(480) as f32 / 480.0);
            assert!((sample - expected).abs() < 1e-6, "{time}");
        }
        // A new level in the middle of a change begins where the old one was.
        desk.set_level(voice, FULL);
        mix(&mut mixer, 240);
        desk.set_level(voice, Level::SILENT);
        assert!((left(&mix(&mut mixer, 1))[0] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_paused_voice_goes_on_from_the_same_place() {
        let (mut desk, mut mixer) = mixer(64);
        let sound = noise(6000);
        let voice = play(&mut desk, RATE, FULL, &sound);
        mix(&mut mixer, 1000);
        desk.pause(voice);
        let out = left(&mix(&mut mixer, 2000));
        assert!(out[480..].iter().all(|sample| *sample == 0.0));
        desk.resume(voice);
        let out = left(&mix(&mut mixer, 1000));
        assert_eq!(out[480..], sound[1000 + 480 + 480..1000 + 480 + 1000]);
    }

    #[test]
    fn a_stopped_voice_fades_and_is_free() {
        let (mut desk, mut mixer) = mixer(64);
        let voice = play(&mut desk, RATE, FULL, &[0.5; 4000]);
        mix(&mut mixer, 100);
        desk.stop(voice);
        let out = left(&mix(&mut mixer, 480));
        assert!(out.windows(2).all(|pair| pair[1] < pair[0]) && out[479] > 0.0);
        assert!(!desk.is_taken(voice));
        assert_eq!(desk.take_voice(), Some(voice));
        desk.feed_frames(voice, &[[0.25; 2]]);
        desk.complete(voice);
        desk.start(voice, RATE, FULL);
        assert_eq!(left(&mix(&mut mixer, 2)), [0.25, 0.0], "nothing of the old sound is left");
    }

    #[test]
    fn a_voice_waits_for_its_feed_and_loses_nothing() {
        let (mut desk, mut mixer) = mixer(64);
        let sound = noise(3000);
        let frames: Vec<[f32; 2]> = sound.iter().map(|sample| [*sample; 2]).collect();
        let voice = desk.take_voice().expect("a free voice");
        desk.feed_frames(voice, &frames[..700]);
        desk.start(voice, RATE, FULL);
        let mut out = left(&mix(&mut mixer, 1000));
        // The last frame is kept, because the one after it isn't known yet.
        assert!(out[699..].iter().all(|sample| *sample == 0.0));
        assert!(desk.starved() > 0);
        out.truncate(699);
        desk.feed_frames(voice, &frames[700..]);
        desk.complete(voice);
        out.extend(left(&mix(&mut mixer, 2301)));
        assert_eq!(out, sound);

        let voice = desk.take_voice().expect("a free voice");
        desk.feed_frames(voice, &frames[..10]);
        desk.start(voice, RATE, FULL);
        mix(&mut mixer, 100);
        desk.stop(voice);
        mix(&mut mixer, 1);
        assert!(!desk.is_taken(voice), "a voice that gets no more frames ends all the same");
    }

    #[test]
    fn blocks_of_any_size_give_the_same() {
        let render = |sizes: &[usize]| {
            let (mut desk, mut mixer) = mixer(64);
            let first = play(&mut desk, 22050, Level { ears: [0.5, 0.25], ..Level::SILENT }, &noise(9000));
            let second = play(&mut desk, 44100, Level { ears: [0.1, 0.7], ..Level::SILENT }, &noise(7000));
            let mut out = Vec::new();
            for round in 0..4 {
                let part: usize = 3000;
                let mut sizes = sizes.iter().copied().cycle();
                let mut left = part;
                while left > 0 {
                    let size = sizes.next().unwrap_or(1).min(left);
                    out.extend(mix(&mut mixer, size));
                    left -= size;
                }
                match round {
                    0 => desk.set_level(first, Level { ears: [0.0, 1.0], ..Level::SILENT }),
                    1 => desk.pause(second),
                    _ => desk.resume(second),
                }
                desk.set_rate(first, 30_000 + round);
            }
            out
        };
        let whole = render(&[3000]);
        for sizes in [&[1_usize][..], &[480], &[7, 256, 257, 1000]] {
            assert_eq!(render(sizes), whole, "blocks of {sizes:?}");
        }
    }

    #[test]
    fn sounds_add_up_and_stay_in_range() {
        let (mut desk, mut mixer) = mixer(64);
        for _ in 0..64 {
            play(&mut desk, RATE, Level { ears: [0.25, 1.0 / 256.0], ..Level::SILENT }, &[0.5; 4]);
        }
        assert_eq!(desk.take_voice(), None);
        assert_eq!(mix(&mut mixer, 5), [[1.0, 0.125], [1.0, 0.125], [1.0, 0.125], [1.0, 0.125], [0.0, 0.0]]);
        mix(&mut mixer, 1);
        assert!(desk.take_voice().is_some());
    }

    #[test]
    fn commands_wait_when_the_mixer_stands_still() {
        let (mut desk, mut mixer) = mixer(64);
        let voice = play(&mut desk, RATE, FULL, &[0.5; 9000]);
        for step in 0..5000 {
            desk.set_level(voice, Level { ears: [step as f32 / 5000.0; 2], ..Level::SILENT });
        }
        desk.set_level(voice, Level { ears: [0.0, 1.0], ..Level::SILENT });
        assert!(!desk.unsent.is_empty());
        while !desk.unsent.is_empty() {
            mix(&mut mixer, 10);
            desk.flush();
        }
        assert_eq!(mix(&mut mixer, 600)[599], [0.0, 0.5]);
    }
}
