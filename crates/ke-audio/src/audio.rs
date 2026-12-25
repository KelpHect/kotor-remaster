use std::io;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ke_frame::{Listener, SoundEvent, SoundSettings};

use crate::director::Director;
use crate::echo::Echoes;
use crate::library::Library;
use crate::mixer::{Mixer, MovieFeed, RATE};
use crate::playing::Hearing;
use crate::tables::Tables;
use crate::walls::Walls;

/// How often it is looked what plays next and has to be decoded.
const PERIOD: Duration = Duration::from_millis(5);

/// Frames that are mixed for a step of the game.
const STEP: usize = RATE as usize / 60;

/// Something about the sound that the game itself doesn't know.
pub enum Setting {
    /// Where the listener is and looks.
    Listener(Listener),
    /// How loud the player wants to hear it.
    Player(SoundSettings),
    /// How rooms echo.
    Echoes(Echoes),
    /// How sounds with a place are shared between the ears.
    Hearing(Hearing),
    /// Where files are read from from now on, such as after another module was mounted.
    Library(Box<dyn Library + Send>),
    /// What stands between the listener and the sounds of the area.
    Walls(Option<Box<dyn Walls + Send>>),
}

impl Setting {
    fn apply(self, director: &mut Director) {
        match self {
            Self::Listener(listener) => director.set_listener(listener),
            Self::Player(settings) => director.set_volumes(&settings),
            Self::Echoes(echoes) => director.set_echoes(echoes),
            Self::Hearing(hearing) => director.set_hearing(hearing),
            Self::Library(library) => director.set_library(library),
            Self::Walls(walls) => director.set_walls(walls),
        }
    }
}

enum Message {
    Step(u64, Vec<SoundEvent>),
    Setting(Setting),
    /// The sound of a movie begins, with this many frames per second.
    StartMovie(usize, u32),
    EndMovie(usize),
}

/// The sound of a game, on a thread of its own that reads and decodes files and decides what is heard.
///
/// Nothing here waits for that thread or for a sound device, and nothing comes back.
#[derive(Debug)]
pub struct Audio {
    /// Prepared here, because only the director's thread has the desk.
    movie: MovieFeed,
    messages: Option<Sender<Message>>,
    thread: Option<JoinHandle<()>>,
}

impl Audio {
    /// Starts the sound. The mixer that comes with it gives the samples to whoever plays them. `begin` runs first on the
    /// thread, which keeps what it gives until the end: a promise of Windows to run it before others, for example.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no thread left.
    pub fn start<T>(
        tables: Tables,
        library: Box<dyn Library + Send>,
        begin: impl FnOnce() -> T + Send + 'static,
    ) -> io::Result<(Self, Mixer)> {
        let (mut director, mixer) = Director::new(tables, library);
        let movie = director.movie();
        let (sender, messages) = mpsc::channel();
        let work = move || {
            let _kept = begin();
            let mut movie_now = None;
            loop {
                let mut next = messages.recv_timeout(PERIOD);
                let start = Instant::now();
                let is_over = loop {
                    match next {
                        Ok(Message::Step(step, events)) => director.step(step, events),
                        Ok(Message::Setting(setting)) => setting.apply(&mut director),
                        Ok(Message::StartMovie(id, rate)) => {
                            movie_now = Some(id);
                            director.start_movie(rate);
                        }
                        // The movie after it may have begun already.
                        Ok(Message::EndMovie(id)) if movie_now == Some(id) => director.stop_movie(),
                        Ok(Message::EndMovie(_)) => {}
                        Err(error) => break error == RecvTimeoutError::Disconnected,
                    }
                    // What plays has to go on, however much waits here.
                    if start.elapsed() > PERIOD {
                        break false;
                    }
                    next = messages.recv_timeout(Duration::ZERO);
                };
                if is_over {
                    break;
                }
                director.update();
            }
            if director.starved() > 0 {
                ke_log::warn!("{} times a sound was decoded too late", director.starved());
            }
        };
        let thread = thread::Builder::new().name("sound".into()).spawn(work)?;
        Ok((Self { movie, messages: Some(sender), thread: Some(thread) }, mixer))
    }

    /// The game has done a step, and asked for these sounds in it.
    pub fn step(&self, step: u64, events: Vec<SoundEvent>) {
        self.send(Message::Step(step, events));
    }

    /// Changes a setting.
    pub fn set(&self, setting: Setting) {
        self.send(Message::Setting(setting));
    }

    /// A way for the sound of a movie, which has this many frames per second. There is one movie at a time.
    pub fn movie(&self, rate: u32) -> MovieSound {
        MovieSound { feed: self.movie.clone(), rate, messages: self.messages.clone() }
    }

    fn send(&self, message: Message) {
        if let Some(messages) = &self.messages {
            // When the thread has panicked, which was reported then, the game goes on without sound.
            let _ = messages.send(message);
        }
    }
}

/// The sound of a movie, on its way from whoever decodes it to the mixer. It ends when this is dropped.
///
/// Nothing here waits. While the game is in [`SoundMode::Movie`](ke_frame::SoundMode::Movie), only this is heard.
#[derive(Debug)]
pub struct MovieSound {
    feed: MovieFeed,
    rate: u32,
    messages: Option<Sender<Message>>,
}

impl MovieSound {
    /// For how many frames there is room now, up to a third of a second.
    pub fn room(&self) -> usize {
        self.feed.room()
    }

    /// Adds the next frames, left and right. There has to be [`room`](Self::room) for them.
    pub fn write(&mut self, frames: &[[f32; 2]]) {
        if self.feed.write(frames)
            && let Some(id) = self.feed.id()
        {
            self.send(Message::StartMovie(id, self.rate));
        }
    }

    /// Says that the movie has no more sound. What was written is still heard.
    pub fn complete(&self) {
        self.feed.complete();
    }

    /// How much of the movie was mixed by now: the clock for its pictures. It stands still when the sound comes too late,
    /// and is ahead of what is heard by the few milliseconds that the device keeps.
    pub fn played(&self) -> Duration {
        Duration::from_secs_f64(self.feed.played() as f64 / f64::from(self.rate))
    }

    fn send(&self, message: Message) {
        if let Some(messages) = &self.messages {
            // As for the sound itself: without its thread, the movie goes on in silence.
            let _ = messages.send(message);
        }
    }
}

impl Drop for MovieSound {
    fn drop(&mut self) {
        if let Some(id) = self.feed.id() {
            self.send(Message::EndMovie(id));
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.messages = None;
        if let Some(thread) = self.thread.take() {
            // Its panic was reported when it happened.
            let _ = thread.join();
        }
    }
}

/// The sound of a game in step with the game itself instead of a sound device, for recordings and tests. The same events
/// always give the same samples.
pub struct Studio {
    director: Director,
    mixer: Mixer,
}

impl Studio {
    /// An empty studio.
    pub fn new(tables: Tables, library: Box<dyn Library + Send>) -> Self {
        let (director, mixer) = Director::new(tables, library);
        Self { director, mixer }
    }

    /// Does what the game asked for in a step, and gives the sound until the next one.
    pub fn step(&mut self, step: u64, events: Vec<SoundEvent>) -> [[f32; 2]; STEP] {
        self.director.step(step, events);
        self.director.update();
        let mut out = [[0.0; 2]; STEP];
        self.mixer.mix(&mut out);
        out
    }

    /// Changes a setting.
    pub fn set(&mut self, setting: Setting) {
        setting.apply(&mut self.director);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use ke_formats::{Game, ReadError, ResRef};
    use ke_frame::{MusicChange, ObjectId, RoomSound, SoundChange, SoundGroup, SoundId, SoundMode};
    use ke_math::Vec3;
    use ke_platform::testing::{Frozen, count_allocations};

    use super::*;
    use crate::director_tests::{full, library, tables};
    use crate::library::SoundFile;
    use crate::playing::tests::MadeUp;

    #[test]
    fn a_sound_reaches_the_mixer_through_its_thread() {
        let (audio, mut mixer) = Audio::start(tables(Game::K2), Box::new(library()), || ()).expect("a thread");
        audio.set(Setting::Player(full()));
        audio.step(1, vec![SoundEvent::Music(MusicChange::Menu(ResRef::new("day")))]);
        let start = Instant::now();
        let mut out = [[0.0; 2]; 480];
        while out[479] != [0.5; 2] {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing is heard");
            thread::sleep(Duration::from_millis(1));
            mixer.mix(&mut out);
        }
        drop(audio);
        // The mixer needs nobody behind it.
        for _ in 0..100 {
            mixer.mix(&mut out);
        }
        assert_eq!(out[479], [0.0; 2]);
    }

    #[test]
    fn what_plays_goes_on_while_many_steps_wait() {
        /// A slow disk that stands still in the middle of its work until something is heard.
        struct Slow {
            files: MadeUp,
            reads: Cell<u32>,
            is_heard: Arc<AtomicBool>,
        }
        impl Library for Slow {
            fn sound(&self, file: SoundFile) -> Result<Option<Vec<u8>>, ReadError> {
                self.reads.set(self.reads.get() + 1);
                thread::sleep(Duration::from_millis(1));
                while self.reads.get() > 100 && !self.is_heard.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(1));
                }
                self.files.sound(file)
            }
        }
        let is_heard = Arc::new(AtomicBool::new(false));
        let disk = Slow { files: library(), reads: Cell::new(0), is_heard: is_heard.clone() };
        let (audio, mut mixer) = Audio::start(tables(Game::K2), Box::new(disk), || ()).expect("a thread");
        audio.set(Setting::Player(full()));
        audio.step(0, vec![SoundEvent::Music(MusicChange::Menu(ResRef::new("day")))]);
        for step in 1..200 {
            audio.step(step, vec![SoundEvent::Line(ResRef::new("line"))]);
        }
        let start = Instant::now();
        let mut out = [[0.0; 2]; 480];
        while out[479] == [0.0; 2] && start.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(1));
            mixer.mix(&mut out);
        }
        // The disk goes on in any case, so that the thread can end.
        is_heard.store(true, Ordering::Relaxed);
        assert_ne!(out[479], [0.0; 2], "nothing is heard");
    }

    #[test]
    fn movies_bring_their_own_sound_and_clock() {
        let (audio, mut mixer) = Audio::start(tables(Game::K1), Box::new(library()), || ()).expect("a thread");
        audio.set(Setting::Player(SoundSettings { movies: 50, ..full() }));
        let mut movie = audio.movie(24_000);
        assert_eq!(movie.played(), Duration::ZERO);
        // A quarter of a second, and a tone that shows whether anything is missing.
        let frames: Vec<[f32; 2]> = (0..6000).map(|time| [time as f32 / 6000.0; 2]).collect();
        assert!(movie.room() >= frames.len());
        movie.write(&frames[..4000]);
        movie.write(&frames[4000..]);
        movie.complete();

        let start = Instant::now();
        let mut heard: Vec<f32> = Vec::new();
        while heard.len() < 13_000 {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing is heard");
            let mut out = [[0.0; 2]; 480];
            mixer.mix(&mut out);
            if out[1][0] == 0.0 && heard.is_empty() {
                thread::sleep(Duration::from_millis(1));
            } else {
                heard.extend(out.map(|[left, _]| left));
            }
        }
        for (time, sample) in heard[..12_000].iter().enumerate() {
            let expected = (time as f32 / 2.0).min(5999.0) / 6000.0 / 2.0;
            assert!((sample - expected).abs() < 1e-5, "{sample} instead of {expected} at {time}");
        }
        assert_eq!(movie.played(), Duration::from_millis(250));

        // The end of an old movie doesn't touch the next one.
        let mut next = audio.movie(48_000);
        next.write(&[[0.5; 2]; 10_000]);
        drop(movie);
        let mut out = [[0.0; 2]; 480];
        while next.played() < Duration::from_millis(150) {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing is heard");
            thread::sleep(Duration::from_millis(1));
            mixer.mix(&mut out);
        }
        assert_eq!(out[479], [0.25; 2]);
        // Another one waits until this one is silent.
        let mut last = audio.movie(48_000);
        assert_eq!(last.room(), 0);
        drop(next);
        while last.room() == 0 {
            assert!(start.elapsed() < Duration::from_secs(20), "the voice doesn't get free");
            thread::sleep(Duration::from_millis(1));
            mixer.mix(&mut out);
        }
        last.write(&[[0.5; 2]; 100]);
        assert_eq!(last.played(), Duration::ZERO);
    }

    /// Every sound of the games' kinds at once: streams, loops, short ones, some far away, and always something new.
    fn busy_step(step: u64) -> Vec<SoundEvent> {
        let name = |text| ResRef::new(text).expect("a name");
        let near = |step: u64| Vec3::new((step % 7) as f32 - 3.0, 2.0, 0.0);
        let sound = ke_frame::Sound {
            name: name(["first", "second", "third", "n_growl"][step as usize % 4]),
            group: [SoundGroup::Combat, SoundGroup::Spell, SoundGroup::PlayerStep][step as usize % 3],
            place: (!step.is_multiple_of(5)).then(|| near(step)),
            volume: 100,
            reach: None,
            variance: None,
        };
        let id = SoundId { owner: ObjectId::new(step as u32 % 9), slot: 0 };
        let mut events = vec![SoundEvent::Play(sound), SoundEvent::Interface(0)];
        match step % 8 {
            0 => events.push(SoundEvent::Start(id, sound)),
            1 => events.push(SoundEvent::Stop(id)),
            2 => events.push(SoundEvent::Change(id, SoundChange::Place(near(step / 3)))),
            3 => events.push(SoundEvent::Music(MusicChange::Menu(Some(name("day"))))),
            4 => events.push(SoundEvent::Room(RoomSound { environment: (step % 23) as u8, ambience: 0.5 })),
            5 => events.push(SoundEvent::Line(Some(name("line")))),
            6 if step % 64 == 6 => events.push(SoundEvent::Mode(SoundMode::Paused)),
            _ => events.push(SoundEvent::Mode(SoundMode::Playing)),
        }
        events
    }

    /// The mixer runs where nothing may hold it up. Here the other thread is stopped in the middle of whatever it does, so
    /// a mixer that needed a lock of it, or the lock of the memory, would wait forever.
    #[test]
    fn the_mixer_never_allocates_and_never_waits_for_the_other_thread() {
        assert_eq!(count_allocations(|| drop(std::hint::black_box(Box::new(1)))), 2, "allocations are counted");
        let (audio, mut mixer) = Audio::start(tables(Game::K1), Box::new(library()), || ()).expect("a thread");
        let thread = audio.thread.as_ref().expect("it runs");
        let mut block = [[0.0; 2]; 480];
        let start = Instant::now();
        let (mut step, mut heard) = (0, 0);
        // On a busy machine the other thread is slow, and a mixer with nothing to do would prove nothing.
        while step < 3000 || heard < 1000 {
            assert!(start.elapsed() < Duration::from_secs(60), "only {heard} of {step} blocks were heard");
            if step == 1500 {
                audio.set(Setting::Hearing(Hearing::Headphones));
                audio.set(Setting::Echoes(Echoes::Rich));
            }
            audio.step(step, busy_step(step));
            // A different moment each time.
            let start = Instant::now();
            while start.elapsed() < Duration::from_micros(step * 37 % 400) {
                std::hint::spin_loop();
            }
            let frozen = Frozen::new(thread).expect("a thread can be stopped");
            let allocations = count_allocations(|| mixer.mix(&mut block));
            drop(frozen);
            assert_eq!(allocations, 0, "step {step}");
            heard += u32::from(block[479] != [0.0; 2]);
            step += 1;
        }
    }

    #[test]
    fn nobody_waits_for_a_device() {
        let (audio, _mixer) = Audio::start(tables(Game::K1), Box::new(library()), || ()).expect("a thread");
        for step in 0..10_000 {
            audio.step(step, vec![SoundEvent::Interface(0)]);
        }
        drop(audio);
    }
}
