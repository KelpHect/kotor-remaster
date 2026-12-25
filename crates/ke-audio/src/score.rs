use ke_formats::{Game, ResRef, Stream};
use ke_frame::{AmbienceChange, AreaAmbience, AreaMusic, SoundGroup, SoundMode};

use crate::playing::{Key, Life, millis};
use crate::stage::{Stage, stream};

/// How long music fades when it ends or changes, and the background when it does.
const MUSIC_FADE: u32 = 800;
const BACKGROUND_FADE: u32 = 6000;

/// How long it takes until a track that couldn't be played is tried again.
const RETRY: u64 = millis(10_000);

/// The music and the background of an area (`CSWCAmbientSound`, K1 0x0068ef80, K2 0x008912f0).
///
/// One track plays at a time. A track ends by itself or fades, and only then the next one is chosen, after a pause. All of
/// this goes on while the game is paused.
#[derive(Debug)]
pub(crate) struct Score {
    music: AreaMusic,
    ambience: AreaAmbience,
    is_night: bool,
    track: Option<Key>,
    /// The file of the last track that was played.
    last: Option<ResRef>,
    /// How long it still takes until the next track after the last one is over, measured from `since`.
    pause: Option<u64>,
    since: u64,
    background: Option<Key>,
    last_background: Option<ResRef>,
    /// The background couldn't be played, and isn't tried again.
    is_silent: bool,
    stinger: Option<Key>,
}

impl Score {
    /// Nothing plays before the first area.
    pub fn new() -> Self {
        let music = AreaMusic { day: 0, night: 0, battle: 0, delay_ms: 1, playing: false, fighting: false };
        Self {
            music,
            ambience: AreaAmbience { day: 0, night: 0, day_volume: 0, night_volume: 0, playing: false },
            is_night: false,
            track: None,
            last: None,
            pause: None,
            since: 0,
            background: None,
            last_background: None,
            is_silent: false,
            stinger: None,
        }
    }

    /// Starts the music and the background of an area (K1 0x0068d4a0).
    pub fn enter(&mut self, music: AreaMusic, ambience: AreaAmbience, is_night: bool, stage: &mut Stage) {
        (self.music, self.ambience, self.is_night) = (music, ambience, is_night);
        stage.stop(&mut self.background);
        if music.fighting {
            self.fight(stage);
        } else if music.playing {
            self.play(stage);
        }
        if ambience.playing {
            self.play_background(stage);
        }
    }

    /// Lets everything fade. The background is still heard when the next area is there already (K1 0x0068e1b0).
    pub fn leave(&mut self, stage: &mut Stage) {
        self.stop(stage);
        (self.music.fighting, self.pause) = (false, None);
        self.stop_background(stage);
    }

    /// Chooses what plays next when something is over.
    pub fn update(&mut self, stage: &mut Stage) {
        if matches!(stage.mode, SoundMode::Movie | SoundMode::Away) {
            return;
        }
        if !plays(self.track, stage) {
            match self.pause {
                Some(pause) if stage.now - self.since >= pause => {
                    self.pause = None;
                    if self.music.fighting { self.fight(stage) } else { self.play(stage) }
                }
                Some(_) => {}
                None if self.music.fighting => self.wait(millis(1000), stage),
                None if self.music.playing => self.wait(millis(self.music.delay_ms.max(1)), stage),
                None => {}
            }
        }
        let is_quiet = self.is_silent || stage.mode == SoundMode::Screen;
        if self.ambience.playing && !is_quiet && !plays(self.background, stage) {
            self.play_background(stage);
        }
    }

    fn wait(&mut self, pause: u64, stage: &Stage) {
        (self.pause, self.since) = (Some(pause), stage.now);
    }

    /// Turns the music of the area on. It starts at once if no other track has to end before (K1 0x0068e1f0).
    pub fn play(&mut self, stage: &mut Stage) {
        if !plays(self.track, stage) {
            let track = if self.is_night { self.music.night } else { self.music.day };
            self.start(track, stage);
        }
        self.music.playing = true;
    }

    /// Turns the music of the area off.
    pub fn stop(&mut self, stage: &mut Stage) {
        fade(self.track, MUSIC_FADE, stage);
        self.music.playing = false;
    }

    fn start(&mut self, track: u32, stage: &mut Stage) {
        let file = stage.tables.music.get(track as usize).and_then(|track| track.file);
        self.track = file.and_then(|name| {
            self.last = Some(name);
            stage.play(stream(Stream::Music, name, SoundGroup::Music, Life::Held, None))
        });
        self.pause = None;
        if self.track.is_none() {
            self.wait(RETRY, stage);
        }
    }

    /// Plays the music of a fight, as soon as the track before has faded (K1 0x0068e610).
    pub fn fight(&mut self, stage: &mut Stage) {
        let Some(battle) = self.battle(stage) else { return };
        self.music.fighting = true;
        if !plays(self.track, stage) {
            self.start(self.music.battle, stage);
        } else if self.last != Some(battle) {
            fade(self.track, MUSIC_FADE, stage);
            self.music.playing = false;
            self.wait(millis(10), stage);
        }
    }

    /// Ends the music of a fight with a stinger. The music of the area comes back after its pause, also if it was off.
    pub fn end_fight(&mut self, stage: &mut Stage) {
        if !self.music.fighting {
            return;
        }
        fade(self.track, MUSIC_FADE, stage);
        self.sting(stage);
        self.play(stage);
        self.music.fighting = false;
    }

    fn battle(&self, stage: &Stage) -> Option<ResRef> {
        stage.tables.music.get(self.music.battle as usize)?.file
    }

    /// K1 0x0068db30, K2 0x00891aa0.
    fn sting(&mut self, stage: &mut Stage) {
        let Some(track) = stage.tables.music.get(self.music.battle as usize) else { return };
        let count = track.stingers.len() as u32;
        let Some(name) = track.stingers.get(stage.random.below(count) as usize).copied() else { return };
        stage.stop(&mut self.stinger);
        let folders = match stage.tables.game {
            Game::K1 => &[Stream::Effect][..],
            Game::K2 => &[Stream::Music, Stream::Effect],
        };
        self.stinger =
            folders.iter().find_map(|folder| stage.play(stream(*folder, name, SoundGroup::Stinger, Life::Held, None)));
    }

    /// Chooses another track for the day (K1 0x0068e490).
    pub fn set_day(&mut self, track: u32, stage: &mut Stage) {
        self.change(self.music.day, stage);
        self.music.day = track;
        self.play(stage);
        self.wait(millis(1), stage);
    }

    /// Chooses another track for the night (K1 0x0068e550).
    pub fn set_night(&mut self, track: u32, stage: &mut Stage) {
        self.change(self.music.night, stage);
        self.music.night = track;
        self.play(stage);
        self.wait(millis(1), stage);
    }

    /// Lets the music fade if it is this track.
    fn change(&mut self, old: u32, stage: &mut Stage) {
        let file = stage.tables.music.get(old as usize).and_then(|track| track.file);
        if plays(self.track, stage) && self.last == file {
            self.stop(stage);
        }
    }

    /// Chooses another track for fights (K1 0x0068e940).
    pub fn set_battle(&mut self, track: u32, stage: &mut Stage) {
        let is_heard = plays(self.track, stage) && self.last == self.battle(stage);
        if is_heard {
            self.end_fight(stage);
        }
        self.music.battle = track;
        if is_heard {
            self.fight(stage);
        }
    }

    /// Chooses another pause between two tracks (K1 0x0068d510).
    pub fn set_delay(&mut self, milliseconds: u32) {
        if milliseconds > 0 {
            self.music.delay_ms = milliseconds;
        }
    }

    /// Goes over to the tracks of the day or the night (K1 0x0068d690).
    pub fn set_time(&mut self, is_night: bool, stage: &mut Stage) {
        if is_night == self.is_night {
            return;
        }
        let track = if self.is_night { self.music.night } else { self.music.day };
        let file = stage.tables.music.get(track as usize).and_then(|track| track.file);
        if file.is_some() && self.last == file {
            // When it is quiet just now, this starts the old track once more.
            self.stop(stage);
            self.play(stage);
        }
        if self.last_background.is_some() && self.last_background == self.background_file(stage) {
            self.stop_background(stage);
            self.play_background(stage);
        }
        self.is_night = is_night;
    }

    /// Changes something about the background (K1 0x0068ed00, 0x0068edc0).
    pub fn change_background(&mut self, change: AmbienceChange, stage: &mut Stage) {
        match change {
            AmbienceChange::Play(true) => self.play_background(stage),
            AmbienceChange::Play(false) => self.stop_background(stage),
            AmbienceChange::Day(track) => self.set_background(false, track, stage),
            AmbienceChange::Night(track) => self.set_background(true, track, stage),
            AmbienceChange::DayVolume(volume) => {
                self.ambience.day_volume = volume;
                self.set_background_volume(stage);
            }
            AmbienceChange::NightVolume(volume) => {
                self.ambience.night_volume = volume;
                self.set_background_volume(stage);
            }
        }
    }

    fn set_background(&mut self, of_night: bool, track: u32, stage: &mut Stage) {
        let old = if of_night { &mut self.ambience.night } else { &mut self.ambience.day };
        let old = std::mem::replace(old, track);
        let file = stage.tables.backgrounds.get(old as usize).copied().flatten();
        if plays(self.background, stage) && self.last_background == file {
            self.stop_background(stage);
        }
        self.play_background(stage);
    }

    fn set_background_volume(&mut self, stage: &mut Stage) {
        if let Some(key) = self.background {
            stage.playing.set_volume(key, self.background_volume());
        }
    }

    fn background_volume(&self) -> u8 {
        if self.is_night { self.ambience.night_volume } else { self.ambience.day_volume }
    }

    fn background_file(&self, stage: &Stage) -> Option<ResRef> {
        let track = if self.is_night { self.ambience.night } else { self.ambience.day };
        stage.tables.backgrounds.get(track as usize).copied().flatten()
    }

    /// Turns the background on. It starts with its full volume (K1 0x0068ea10).
    fn play_background(&mut self, stage: &mut Stage) {
        self.ambience.playing = true;
        if plays(self.background, stage) {
            return;
        }
        self.background = self.background_file(stage).and_then(|name| {
            self.last_background = Some(name);
            let request = stream(Stream::Music, name, SoundGroup::AreaLoop, Life::Repeating, None);
            stage.play(crate::playing::Request { volume: self.background_volume(), ..request })
        });
        self.is_silent = self.background.is_none();
    }

    fn stop_background(&mut self, stage: &mut Stage) {
        fade(self.background, BACKGROUND_FADE, stage);
        self.ambience.playing = false;
        self.is_silent = false;
    }
}

fn plays(key: Option<Key>, stage: &Stage) -> bool {
    key.is_some_and(|key| stage.playing.has(key))
}

fn fade(key: Option<Key>, milliseconds: u32, stage: &mut Stage) {
    if let Some(key) = key {
        stage.playing.fade(key, milliseconds);
    }
}
