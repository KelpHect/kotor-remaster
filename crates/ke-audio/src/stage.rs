use std::collections::HashMap;

use ke_formats::{ResRef, Stream};
use ke_frame::{SoundGroup, SoundMode};
use ke_math::Vec3;

use crate::file::SoundInfo;
use crate::library::{Library, SoundFile, read};
use crate::playing::{Key, Life, Playing, Request, millis};
use crate::random::Random;
use crate::tables::Tables;

/// What everything that decides about sounds needs for it.
pub(crate) struct Stage {
    pub playing: Playing,
    pub tables: Tables,
    pub random: Random,
    /// How many frames were mixed by now.
    pub now: u64,
    pub mode: SoundMode,
    library: Box<dyn Library + Send>,
    lengths: HashMap<SoundFile, Option<u64>>,
}

impl Stage {
    pub fn new(playing: Playing, tables: Tables, library: Box<dyn Library + Send>) -> Self {
        let random = Random::new(2);
        Self { playing, tables, random, now: 0, mode: SoundMode::Playing, library, lengths: HashMap::new() }
    }

    /// Reads the sounds from somewhere else from now on.
    pub fn set_library(&mut self, library: Box<dyn Library + Send>) {
        self.library = library;
        self.lengths.clear();
    }

    pub fn play(&mut self, request: Request) -> Option<Key> {
        self.playing.play(request, &*self.library)
    }

    pub fn update_playing(&mut self) {
        self.playing.update(&*self.library);
    }

    /// How long a sound lasts, in frames of the mixer. `None` when there is no such sound.
    pub fn length(&mut self, file: SoundFile) -> Option<u64> {
        let library = &self.library;
        *self.lengths.entry(file).or_insert_with(|| {
            let info = SoundInfo::read(&read(&**library, file)?);
            let info = info.inspect_err(|error| ke_log::warn!("the sound {}: {error}", file.name)).ok()?;
            Some(millis(info.milliseconds()))
        })
    }

    pub fn stop(&mut self, key: &mut Option<Key>) {
        if let Some(key) = key.take() {
            self.playing.stop(key);
        }
    }
}

/// A short sound from the resources.
pub(crate) fn sample(name: ResRef, group: SoundGroup, life: Life, place: Option<Vec3>) -> Request {
    let file = SoundFile { name, stream: None };
    Request { file, group, life, place, volume: 127, reach: None, pitch: None, echoes: true }
}

/// A sound that is streamed from one of the folders.
pub(crate) fn stream(stream: Stream, name: ResRef, group: SoundGroup, life: Life, place: Option<Vec3>) -> Request {
    let file = SoundFile { name, stream: Some(stream) };
    Request { file, ..sample(name, group, life, place) }
}
