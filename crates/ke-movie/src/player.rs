use std::collections::VecDeque;
use std::io::{self, Read, Seek};
use std::panic::resume_unwind;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::{AudioDecoder, Info, Movie, MovieError, Picture, Result, VideoDecoder};

/// How many pictures are decoded ahead. In the games' movies that is a quarter of a second.
const AHEAD: usize = 8;

/// How many seconds of sound wait at most before decoding stops. A file has the sound for a picture three quarters of a
/// second before the picture.
const SOUND_AHEAD: u32 = 2;

const UNPOISONED: &str = "decoding runs outside the lock";

/// Plays a movie: decodes ahead on a thread of its own, and hands out the picture and the sound for a time.
///
/// The player has no clock. The caller says what time it is in the movie, best by the samples that the sound device has
/// played. The movie is over at [`Info::end`], whether or not everything was decoded by then.
///
/// Dropping the player stops everything at once.
#[derive(Debug)]
pub struct Player {
    info: Info,
    shared: Arc<Shared>,
    /// The picture that was handed out last.
    shown: Option<Decoded>,
    /// The worker's. Gone when the worker is.
    thread: Option<JoinHandle<()>>,
}

/// The picture that is on at some time.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    /// The number of its frame. As long as it stays the same, so does the picture.
    pub frame: u32,
    /// The picture itself.
    pub picture: &'a Picture,
}

/// What the player and its worker have in common.
#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    /// The worker sleeps here while everything is far enough ahead.
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// Decoded pictures that nobody asked for yet, in their order.
    pictures: VecDeque<Decoded>,
    /// Decoded sound that nobody took yet.
    samples: VecDeque<[f32; 2]>,
    /// How many samples of the movie come before the first of [`samples`](Self::samples).
    position: u64,
    /// Where to go on. The worker takes it out when it goes there.
    target: Option<Target>,
    error: Option<MovieError>,
    is_closed: bool,
}

#[derive(Clone, Debug)]
struct Decoded {
    frame: u32,
    picture: Arc<Picture>,
}

/// A place in the movie.
#[derive(Clone, Copy, Debug, Default)]
struct Target {
    frame: u32,
    sample: u64,
}

/// Decodes one frame after the other for a player.
struct Worker<R> {
    shared: Arc<Shared>,
    movie: Movie<R>,
    video: VideoDecoder,
    /// The decoder of the track that is played, and its place among the tracks.
    audio: Option<(usize, AudioDecoder)>,
    /// The frame that is decoded next.
    frame: u32,
    /// How many samples come before it in the file.
    sample: u64,
    /// The first frame that has to be decoded to get to the target.
    first_picture: u32,
    /// Nothing before this place is handed out.
    target: Target,
    /// The picture before the next one.
    before: Arc<Picture>,
    /// All pictures. One that nobody else holds is free for the next frame.
    pictures: Vec<Arc<Picture>>,
    samples: Vec<[f32; 2]>,
}

impl Player {
    /// Starts to decode `movie`. Sound track 0 is played, like in the original.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses to start a thread.
    pub fn new<R: Read + Seek + Send + 'static>(movie: Movie<R>) -> io::Result<Self> {
        let info = movie.info().clone();
        let shared = Arc::<Shared>::default();
        let worker = {
            let shared = shared.clone();
            move || Worker::new(movie, shared).run()
        };
        // Not one of the background threads of ke-jobs: they step back for everything else, and a busy PC would stop the
        // movie for seconds.
        let thread = thread::Builder::new().name("movie".into()).spawn(worker)?;
        Ok(Self { info, shared, shown: None, thread: Some(thread) })
    }

    /// What the header of the movie says.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// The picture that is on at `time`, counted from the start of the movie. Never waits.
    ///
    /// `None` when it isn't decoded yet: at the start, and after [`seek`](Self::seek). When decoding falls behind later,
    /// the last picture stays on. Time only goes forward here.
    pub fn picture(&mut self, time: Duration) -> Option<Shown<'_>> {
        let due = self.info.rate.frame_at(time);
        let mut state = self.shared.lock();
        if state.target.is_none() {
            while let Some(next) = state.pictures.pop_front_if(|next| u64::from(next.frame) <= due) {
                self.shown = Some(next);
            }
        }
        drop(state);
        self.shared.changed.notify_one();
        // The worker ends before the player only with a panic, which goes on here.
        if let Some(Err(panic)) = self.thread.take_if(|thread| thread.is_finished()).map(JoinHandle::join) {
            resume_unwind(panic);
        }
        self.shown.as_ref().map(|shown| Shown { frame: shown.frame, picture: &shown.picture })
    }

    /// Moves the next samples to `output`, left and right, and returns how many there were. Never waits.
    ///
    /// The first sample belongs to the start of the movie, or to the time of the last [`seek`](Self::seek). Somebody has to
    /// take the samples, even without a sound device: the pictures stop when the sound isn't taken for a second.
    pub fn samples(&mut self, output: &mut [[f32; 2]]) -> usize {
        let mut state = self.shared.lock();
        if state.target.is_some() {
            return 0;
        }
        let count = output.len().min(state.samples.len());
        for (output, sample) in output.iter_mut().zip(state.samples.drain(..count)) {
            *output = sample;
        }
        state.position += count as u64;
        drop(state);
        self.shared.changed.notify_one();
        count
    }

    /// Goes to `time`. Picture and sound go on from there as soon as they are decoded.
    ///
    /// The games' movies can only be decoded from their start, because every picture is made from the one before. The way
    /// back, or far ahead, takes time: ScnMov01 of K2 needs 8 seconds from end to end on a busy PC.
    pub fn seek(&mut self, time: Duration) {
        let frame = self.info.rate.frame_at(time).min(u64::from(self.info.frames - 1)) as u32;
        let rate = played_track(&self.info).map_or(0, |track| self.info.audio[track].rate);
        let sample = time.as_nanos() * u128::from(rate) / 1_000_000_000;
        self.shown = None;
        self.shared.lock().target = Some(Target { frame, sample: sample.try_into().unwrap_or(u64::MAX) });
        self.shared.changed.notify_one();
    }

    /// Why decoding stopped, once. What was decoded before is still handed out.
    pub fn take_error(&mut self) -> Option<MovieError> {
        self.shared.lock().error.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.lock().is_closed = true;
        self.shared.changed.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect(UNPOISONED)
    }
}

/// The place of the sound track that the original plays: that with number 0.
fn played_track(info: &Info) -> Option<usize> {
    info.audio.iter().position(|track| track.id == 0)
}

impl<R: Read + Seek> Worker<R> {
    fn new(movie: Movie<R>, shared: Arc<Shared>) -> Self {
        let info = movie.info();
        let track = played_track(info);
        // While one is decoded, fewer than `AHEAD` wait, one is on screen, and one is the picture before.
        let picture = || Arc::new(Picture::new(info.width, info.height));
        let pictures = Vec::from_iter(std::iter::repeat_with(picture).take(AHEAD + 2));
        // A packet has up to a second of sound.
        let a_second = track.map_or(0, |track| info.audio[track].rate as usize);
        {
            let mut state = shared.lock();
            state.pictures.reserve(AHEAD);
            state.samples.reserve((SOUND_AHEAD as usize + 1) * a_second);
        }
        Self {
            shared,
            video: VideoDecoder::new(info),
            audio: track.map(|track| (track, AudioDecoder::new(&info.audio[track]))),
            frame: 0,
            sample: 0,
            first_picture: 0,
            target: Target::default(),
            before: pictures[0].clone(),
            pictures,
            samples: Vec::with_capacity(a_second),
            movie,
        }
    }

    /// Decodes until the player is dropped.
    fn run(mut self) {
        while self.wait_for_work() {
            self.samples.clear();
            let decoded = self.decode_frame();
            let mut state = self.shared.lock();
            match decoded {
                Ok(picture) => {
                    state.samples.extend(&self.samples);
                    state.pictures.extend(picture);
                }
                Err(error) => {
                    state.error = Some(error);
                    self.frame = self.movie.info().frames;
                }
            }
        }
    }

    /// Waits until the next frame is wanted. Returns false when the player is gone.
    fn wait_for_work(&mut self) -> bool {
        let frames = self.movie.info().frames;
        let sound =
            self.audio.as_ref().map_or(1, |(track, _)| (SOUND_AHEAD * self.movie.info().audio[*track].rate) as usize);
        let shared = self.shared.clone();
        let mut state = shared.lock();
        loop {
            if state.is_closed {
                return false;
            }
            if let Some(target) = state.target.take() {
                self.go_to(target, &mut state);
            }
            if self.frame < frames && state.pictures.len() < AHEAD && state.samples.len() < sound {
                return true;
            }
            state = shared.changed.wait(state).expect(UNPOISONED);
        }
    }

    /// Prepares for going on at `target`.
    fn go_to(&mut self, target: Target, state: &mut State) {
        let oldest = state.pictures.front().map_or(self.frame, |picture| picture.frame);
        if target.frame < oldest || target.sample < state.position {
            // The sound of a frame can lie anywhere before it, so its way is always followed from the start.
            (self.frame, self.sample) = (0, 0);
            self.first_picture = target.frame;
            while !self.movie.is_key_frame(self.first_picture) && self.first_picture > 0 {
                self.first_picture -= 1;
            }
            state.pictures.clear();
            state.samples.clear();
            state.error = None;
        }
        while state.pictures.pop_front_if(|picture| picture.frame < target.frame).is_some() {}
        let passed = target.sample.saturating_sub(state.position).min(state.samples.len() as u64) as usize;
        state.samples.drain(..passed);
        state.position = target.sample;
        self.target = target;
    }

    /// Decodes the next frame. Its sound goes to `samples`, and its picture is returned, both only from the target on.
    fn decode_frame(&mut self) -> Result<Option<Decoded>> {
        let frame = self.movie.read(self.frame)?;
        let number = self.frame;
        self.frame += 1;
        if let Some((track, decoder)) = &mut self.audio
            && let Some(packet) = frame.audio(*track)
        {
            let start = self.sample;
            self.sample += packet.samples as u64;
            // The start of a block needs the end of the one before.
            if self.sample + decoder.shared() as u64 > self.target.sample {
                decoder.decode(&packet, &mut self.samples)?;
                let passed = self.target.sample.saturating_sub(start).min(self.samples.len() as u64);
                self.samples.drain(..passed as usize);
            } else {
                decoder.restart();
            }
        }
        if number < self.first_picture {
            return Ok(None);
        }
        let is_free = |picture: &&mut Arc<Picture>| Arc::strong_count(picture) == 1;
        let picture = self.pictures.iter_mut().find(is_free).expect("there are more pictures than can be in use");
        self.video.decode(frame.video(), &self.before, Arc::make_mut(picture))?;
        self.before = picture.clone();
        Ok((number >= self.target.frame).then(|| Decoded { frame: number, picture: self.before.clone() }))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, SeekFrom};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, TryRecvError};
    use std::time::Instant;

    use super::*;
    use crate::testing::{movie, noise};

    /// Long enough for any machine; only a failing test waits for it.
    const SOON: Duration = Duration::from_secs(20);

    fn open(file: &[u8]) -> Movie<Cursor<Vec<u8>>> {
        Movie::new(Cursor::new(file.to_vec())).expect("a whole movie")
    }

    fn play(file: &[u8]) -> Player {
        Player::new(open(file)).expect("a thread starts")
    }

    /// Asks until there is an answer.
    fn wait_for<T>(mut ask: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(answer) = ask() {
                return answer;
            }
            assert!(start.elapsed() < SOON, "nothing came");
            thread::sleep(Duration::from_micros(200));
        }
    }

    /// The brightness of the picture that is on at `time`, when it is there.
    fn picture_at(player: &mut Player, time: Duration) -> u8 {
        let due = player.info().rate.frame_at(time);
        wait_for(|| {
            let shown = player.picture(time)?;
            assert!(u64::from(shown.frame) <= due, "frame {} is on too early", shown.frame);
            (u64::from(shown.frame) == due).then(|| shown.picture.y.row(0)[0])
        })
    }

    fn take_samples(player: &mut Player, count: usize) -> Vec<[f32; 2]> {
        let mut samples = vec![[f32::NAN; 2]; count];
        let mut taken = 0;
        wait_for(|| {
            taken += player.samples(&mut samples[taken..]);
            (taken == count).then_some(())
        });
        samples
    }

    /// The brightness of all pictures, and all samples, decoded without a player.
    fn decode_all(file: &[u8]) -> (Vec<u8>, Vec<[f32; 2]>) {
        let mut movie = open(file);
        let info = movie.info().clone();
        let (mut video, mut audio) = (VideoDecoder::new(&info), AudioDecoder::new(&info.audio[0]));
        let mut before = Picture::new(info.width, info.height);
        let mut picture = before.clone();
        let (mut pictures, mut samples) = (Vec::new(), Vec::new());
        for number in 0..info.frames {
            let frame = movie.read(number).expect("a whole frame");
            video.decode(frame.video(), &before, &mut picture).expect("a whole picture");
            std::mem::swap(&mut before, &mut picture);
            pictures.push(before.y.row(0)[0]);
            if let Some(packet) = frame.audio(0) {
                audio.decode(&packet, &mut samples).expect("a whole packet");
            }
        }
        (pictures, samples)
    }

    #[test]
    fn pictures_and_sound_come_in_their_order() {
        let file = movie(100);
        let (pictures, samples) = decode_all(&file);
        let mut player = play(&file);
        let mut played = Vec::new();
        let mut places = Vec::new();
        // More often than there are pictures, like a display does it.
        for step in 0..240 {
            let time = Duration::from_secs(1) * step / 60;
            let due = player.info().rate.frame_at(time) as usize;
            assert_eq!(picture_at(&mut player, time), pictures[due], "at {time:?}");
            places.extend(player.picture(time).map(|shown| shown.picture.y.row(0).as_ptr()));
            played.extend(take_samples(&mut player, samples.len() / 240));
        }
        assert_eq!(played, samples[..played.len()]);
        places.sort_unstable();
        places.dedup();
        assert!(places.len() <= AHEAD + 2, "{} pictures were made", places.len());
        // The last picture stays on.
        assert_eq!(player.picture(SOON).map(|shown| shown.frame), Some(99));
    }

    #[test]
    fn a_seek_goes_on_as_if_everything_before_was_played() {
        let file = movie(100);
        let (pictures, samples) = decode_all(&file);
        let mut player = play(&file);
        let mut random = noise(7);
        for step in 0..60 {
            // Far away, near by, and before the last seek was done.
            let time = Duration::from_millis(random(3990).into());
            player.seek(time);
            if step % 5 == 0 {
                continue;
            }
            for time in [time, time + Duration::from_millis(random(100).into())] {
                let rate = player.info().rate;
                let due = rate.frame_at(time).min(99) as u32;
                assert_eq!(picture_at(&mut player, rate.start_of(due)), pictures[due as usize], "at {time:?}");
            }
            let first = (time.as_nanos() * 11025 / 1_000_000_000) as usize;
            let count = random(4000) as usize;
            assert_eq!(take_samples(&mut player, count), samples[first..first + count], "at {time:?}");
        }
    }

    #[test]
    fn a_damaged_frame_ends_the_movie_after_the_ones_before() {
        let mut file = movie(20);
        let place = 56 + 4 * 12;
        let start = u32::from_le_bytes(file[place..place + 4].try_into().expect("four bytes")) as usize;
        // The size of the sound of frame 12.
        file[start..start + 4].fill(0xff);
        let mut player = play(&file);
        let rate = player.info().rate;
        let error = loop {
            picture_at(&mut player, rate.start_of(5));
            player.samples(&mut [[0.0; 2]; 480]);
            if let Some(error) = player.take_error() {
                break error;
            }
        };
        assert!(error.to_string().contains("doesn't fit into its frame"), "{error}");
        picture_at(&mut player, rate.start_of(11));
        assert_eq!(player.picture(rate.start_of(15)).map(|shown| shown.frame), Some(11));
        assert!(player.take_error().is_none());
        player.seek(Duration::ZERO);
        picture_at(&mut player, rate.start_of(3));
    }

    #[test]
    fn pictures_wait_for_the_sound_to_be_taken() {
        let file = movie(100);
        let mut player = play(&file);
        let mut last = 0;
        // Sound for two seconds is 46 blocks, one for each frame.
        while last < 45 {
            last = player.picture(SOON).map_or(0, |shown| shown.frame);
        }
        thread::sleep(Duration::from_millis(50));
        assert_eq!(player.picture(SOON).map(|shown| shown.frame), Some(45));
        take_samples(&mut player, 480);
        wait_for(|| player.picture(SOON).filter(|shown| shown.frame == 46).map(|_| ()));
    }

    /// A file that can be held: then whoever reads it says so, and waits until the test lets go.
    struct HeldFile {
        file: Cursor<Vec<u8>>,
        is_held: Arc<AtomicBool>,
        reading: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        dropped: mpsc::Sender<()>,
    }

    impl Read for HeldFile {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.is_held.load(Ordering::SeqCst) {
                self.reading.send(()).expect("the test listens");
                self.release.recv().expect("the test lets go");
            }
            self.file.read(buffer)
        }
    }

    impl Seek for HeldFile {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.file.seek(to)
        }
    }

    impl Drop for HeldFile {
        fn drop(&mut self) {
            let _ = self.dropped.send(());
        }
    }

    #[test]
    fn dropping_the_player_does_not_wait_for_the_work() {
        let ((tell_reading, reading), (let_go, release), (tell_dropped, dropped)) =
            (mpsc::channel(), mpsc::channel(), mpsc::channel());
        let is_held = Arc::new(AtomicBool::new(false));
        let file = HeldFile {
            file: Cursor::new(movie(3)),
            is_held: is_held.clone(),
            reading: tell_reading,
            release,
            dropped: tell_dropped,
        };
        let movie = Movie::new(file).expect("a whole movie");
        is_held.store(true, Ordering::SeqCst);
        let player = Player::new(movie).expect("a thread starts");
        reading.recv().expect("the worker reads the first frame");

        // From here on the worker is inside the file until the test lets go. Waiting for it would never end.
        let (tell_done, done) = mpsc::channel();
        thread::spawn(move || {
            drop(player);
            let _ = tell_done.send(());
        });
        done.recv_timeout(SOON).expect("dropping the player returns while the worker is busy");
        assert_eq!(dropped.try_recv(), Err(TryRecvError::Empty), "the worker still has the file");
        let_go.send(()).expect("the worker waits for this");
        dropped.recv().expect("the worker ends without reading on");
    }
}
