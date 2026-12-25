use std::io;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ke_frame::{Listener, SoundEvent};

use crate::director::Director;
use crate::echo::Echoes;
use crate::groups::Volumes;
use crate::library::{Library, Walls};
use crate::mixer::{Mixer, RATE};
use crate::tables::Tables;

/// How often it is looked what plays next and has to be decoded.
const PERIOD: Duration = Duration::from_millis(5);

/// Frames that are mixed for a step of the game.
const STEP: usize = RATE as usize / 60;

/// Something about the sound that the game itself doesn't know.
pub enum Setting {
    /// Where the listener is and looks.
    Listener(Listener),
    /// How loud the player wants to hear it.
    Volumes(Volumes),
    /// How rooms echo.
    Echoes(Echoes),
    /// Where files are read from from now on, such as after another module was mounted.
    Library(Box<dyn Library + Send>),
    /// What stands between the listener and the sounds of the area.
    Walls(Option<Box<dyn Walls + Send>>),
}

impl Setting {
    fn apply(self, director: &mut Director) {
        match self {
            Self::Listener(listener) => director.set_listener(listener),
            Self::Volumes(volumes) => director.set_volumes(volumes),
            Self::Echoes(echoes) => director.set_echoes(echoes),
            Self::Library(library) => director.set_library(library),
            Self::Walls(walls) => director.set_walls(walls),
        }
    }
}

enum Message {
    Step(u64, Vec<SoundEvent>),
    Setting(Setting),
}

/// The sound of a game, on a thread of its own that reads and decodes files and decides what is heard.
///
/// Nothing here waits for that thread or for a sound device, and nothing comes back.
#[derive(Debug)]
pub struct Sound {
    messages: Option<Sender<Message>>,
    thread: Option<JoinHandle<()>>,
}

impl Sound {
    /// Starts the sound. The mixer that comes with it gives the samples to whoever plays them.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no thread left.
    pub fn start(tables: Tables, library: Box<dyn Library + Send>) -> io::Result<(Self, Mixer)> {
        let (mut director, mixer) = Director::new(tables, library);
        let (sender, messages) = mpsc::channel();
        let work = move || {
            loop {
                let mut next = messages.recv_timeout(PERIOD);
                let is_over = loop {
                    match next {
                        Ok(Message::Step(step, events)) => director.step(step, events),
                        Ok(Message::Setting(setting)) => setting.apply(&mut director),
                        Err(error) => break error == RecvTimeoutError::Disconnected,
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
        Ok((Self { messages: Some(sender), thread: Some(thread) }, mixer))
    }

    /// The game has done a step, and asked for these sounds in it.
    pub fn step(&self, step: u64, events: Vec<SoundEvent>) {
        self.send(Message::Step(step, events));
    }

    /// Changes a setting.
    pub fn set(&self, setting: Setting) {
        self.send(Message::Setting(setting));
    }

    fn send(&self, message: Message) {
        if let Some(messages) = &self.messages {
            // When the thread has panicked, which was reported then, the game goes on without sound.
            let _ = messages.send(message);
        }
    }
}

impl Drop for Sound {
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
    use std::time::Instant;

    use ke_formats::{Game, ResRef};
    use ke_frame::MusicChange;

    use super::*;
    use crate::director_tests::{library, tables};

    #[test]
    fn a_sound_reaches_the_mixer_through_its_thread() {
        let (sound, mut mixer) = Sound::start(tables(Game::K2), Box::new(library())).expect("a thread");
        sound.set(Setting::Volumes(Volumes { music: 1.0, voice: 1.0, effects: 1.0, movie: 1.0 }));
        sound.step(1, vec![SoundEvent::Music(MusicChange::Menu(ResRef::new("day")))]);
        let start = Instant::now();
        let mut out = [[0.0; 2]; 480];
        while out[479] != [0.5; 2] {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing is heard");
            thread::sleep(Duration::from_millis(1));
            mixer.mix(&mut out);
        }
        drop(sound);
        // The mixer needs nobody behind it.
        for _ in 0..100 {
            mixer.mix(&mut out);
        }
        assert_eq!(out[479], [0.0; 2]);
    }

    #[test]
    fn nobody_waits_for_a_device() {
        let (sound, _mixer) = Sound::start(tables(Game::K1), Box::new(library())).expect("a thread");
        for step in 0..10_000 {
            sound.step(step, vec![SoundEvent::Interface(0)]);
        }
        drop(sound);
    }
}
