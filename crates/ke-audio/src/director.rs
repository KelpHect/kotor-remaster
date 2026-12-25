use std::collections::HashMap;

use ke_formats::{ResRef, Stream};
use ke_frame::{
    Bark, Footstep, Listener, Maker, MusicChange, ObjectId, Role, Sound, SoundChange, SoundEvent, SoundGroup, SoundId,
    SoundSettings, TimeOfDay, Voice,
};

use crate::echo::Echoes;
use crate::emitters::Emitters;
use crate::groups::Volumes;
use crate::library::Library;
use crate::mixer::{Mixer, MovieFeed, RATE};
use crate::playing::{Hearing, Key, Life, Pitch, Playing, Request};
use crate::score::Score;
use crate::stage::{Stage, sample, stream};
use crate::tables::Tables;
use crate::walls::Walls;

/// How long the music of menus and conversations fades (K1 0x0062fb90).
const FADE: u32 = 500;

/// Frames of the mixer in one step of the game.
const STEP: u64 = RATE as u64 / 60;

/// Turns what the game asks for into sounds that play.
pub(crate) struct Director {
    stage: Stage,
    volumes: Volumes,
    /// The clock of the game in frames of the mixer.
    clock: u64,
    time: TimeOfDay,
    score: Score,
    emitters: Option<Emitters>,
    /// The sounds that the game started.
    started: HashMap<SoundId, Key>,
    /// What creatures call at the moment.
    calls: HashMap<ObjectId, Key>,
    /// Each button of the interface has one sound.
    interface: HashMap<u8, Key>,
    line: Option<Key>,
    bark: Option<(ObjectId, Key)>,
    /// The last placed sound that was streamed because of its name.
    named: Option<Key>,
    conversation: Option<Key>,
    menu: Option<Key>,
    loading: Option<Key>,
}

impl Director {
    /// A director, and the mixer that does what it says.
    pub fn new(tables: Tables, library: Box<dyn Library + Send>) -> (Self, Mixer) {
        let (playing, mixer) = Playing::new(tables.game, tables.groups.clone());
        let this = Self {
            stage: Stage::new(playing, tables, library),
            volumes: Volumes::from(&SoundSettings::default()),
            clock: 0,
            time: TimeOfDay { night: false, hour: 12 },
            score: Score::new(),
            emitters: None,
            started: HashMap::new(),
            calls: HashMap::new(),
            interface: HashMap::new(),
            line: None,
            bark: None,
            named: None,
            conversation: None,
            menu: None,
            loading: None,
        };
        (this, mixer)
    }

    pub fn set_library(&mut self, library: Box<dyn Library + Send>) {
        self.stage.set_library(library);
    }

    pub fn set_walls(&mut self, walls: Option<Box<dyn Walls + Send>>) {
        self.stage.playing.set_walls(walls);
    }

    pub fn set_listener(&mut self, listener: Listener) {
        self.stage.playing.set_listener(listener);
    }

    pub fn set_hearing(&mut self, hearing: Hearing) {
        self.stage.playing.set_hearing(hearing);
    }

    pub fn set_echoes(&mut self, echoes: Echoes) {
        self.stage.playing.set_echoes(echoes);
    }

    pub fn set_volumes(&mut self, settings: &SoundSettings) {
        self.volumes = settings.into();
        self.stage.playing.set_volumes(self.volumes);
    }

    /// The feed for the sound of movies.
    pub fn movie(&self) -> MovieFeed {
        self.stage.playing.movie()
    }

    /// Plays what comes through the feed of the movie.
    pub fn start_movie(&mut self, rate: u32) {
        self.stage.playing.start_movie(rate);
    }

    pub fn stop_movie(&mut self) {
        self.stage.playing.stop_movie();
    }

    /// The clock of the game has come to this step, in which these sounds were asked for.
    pub fn step(&mut self, step: u64, events: Vec<SoundEvent>) {
        self.clock = self.clock.max(step * STEP);
        for event in events {
            self.handle(event);
        }
    }

    /// How often a sound had to wait because it wasn't decoded in time.
    pub fn starved(&self) -> u64 {
        self.stage.playing.starved()
    }

    /// Goes on to the present time of the mixer.
    pub fn update(&mut self) {
        self.stage.now = self.stage.playing.mixed();
        self.score.update(&mut self.stage);
        if let Some(emitters) = &mut self.emitters {
            emitters.update(self.clock, self.time, &mut self.stage);
        }
        self.stage.update_playing();
        let playing = &self.stage.playing;
        self.started.retain(|_, key| playing.has(*key));
        self.calls.retain(|_, key| playing.has(*key));
    }

    fn handle(&mut self, event: SoundEvent) {
        let stage = &mut self.stage;
        match event {
            SoundEvent::Play(sound) => self.play(sound),
            SoundEvent::Start(id, sound) => {
                let mut old = self.started.remove(&id);
                stage.stop(&mut old);
                if let Some(key) = stage.play(request(sound, Life::Repeating)) {
                    self.started.insert(id, key);
                }
            }
            SoundEvent::Change(id, change) => {
                let Some(key) = self.started.get(&id).copied() else { return };
                match change {
                    SoundChange::Place(place) => stage.playing.set_place(key, place),
                    SoundChange::Volume(volume) => stage.playing.set_volume(key, volume),
                    SoundChange::Rate(times) if (0.5..=2.0).contains(&times) => stage.playing.set_pitch(key, times),
                    SoundChange::Rate(_) => {}
                }
            }
            SoundEvent::Stop(id) => stage.stop(&mut self.started.remove(&id)),
            SoundEvent::Footstep(step) => self.footstep(step),
            SoundEvent::Voice(voice) => self.call(voice),
            SoundEvent::Line(name) => {
                stage.stop(&mut self.line);
                self.line =
                    name.and_then(|name| stage.play(stream(Stream::Voice, name, SoundGroup::Speech, Life::Held, None)));
            }
            SoundEvent::Bark(speaker, bark) => self.bark(speaker, bark),
            SoundEvent::Interface(row) => {
                stage.stop(&mut self.interface.remove(&row));
                let name = stage.tables.interface.get(usize::from(row)).copied().flatten();
                let key = name.and_then(|name| stage.play(sample(name, SoundGroup::Interface, Life::Held, None)));
                self.interface.extend(key.map(|key| (row, key)));
            }
            SoundEvent::EnterArea(area) => {
                self.leave_area();
                self.time = area.time;
                self.score.enter(area.music, area.ambience, area.time.night, &mut self.stage);
                self.emitters = Some(Emitters::new(area.objects, self.clock, &mut self.stage));
            }
            SoundEvent::LeaveArea => self.leave_area(),
            SoundEvent::Music(change) => self.change_music(change),
            SoundEvent::Ambience(change) => self.score.change_background(change, stage),
            SoundEvent::Object(id, change) => {
                if let Some(emitters) = &mut self.emitters {
                    emitters.change(id, change, self.clock, stage);
                }
            }
            SoundEvent::TimeOfDay(time) => {
                self.time = time;
                self.score.set_time(time.night, stage);
            }
            SoundEvent::Room(room) => stage.playing.set_room(room.ambience, room.environment),
            SoundEvent::Conversation(goes_on) => stage.playing.set_conversation(goes_on),
            SoundEvent::Mode(mode) => {
                stage.mode = mode;
                stage.playing.set_mode(mode);
            }
        }
    }

    /// Ends everything that belongs to the area (K1 0x00609410). The interface and the music of menus go on.
    fn leave_area(&mut self) {
        let stage = &mut self.stage;
        self.score.leave(stage);
        if let Some(emitters) = self.emitters.take() {
            emitters.end(stage);
        }
        let started = self.started.drain().map(|(_, key)| key);
        let held = started.chain(self.calls.drain().map(|(_, key)| key)).chain(self.bark.take().map(|(_, key)| key));
        for key in held {
            stage.playing.stop(key);
        }
        for key in [&mut self.line, &mut self.named, &mut self.conversation] {
            stage.stop(key);
        }
        stage.playing.stop_unheld();
        stage.playing.set_conversation(false);
        stage.playing.set_room(1.0, 0);
    }

    fn play(&mut self, sound: Sound) {
        // Voices of creatures are streamed, and only one at a time is played like this (K1 0x005d7680).
        let name = sound.name.as_str();
        let is_voice = matches!(name.as_bytes(), [b'c' | b'p' | b'n', b'_', ..]);
        if sound.place.is_some() && is_voice {
            self.stage.stop(&mut self.named);
            let voice = stream(Stream::Effect, sound.name, sound.group, Life::Held, sound.place);
            self.named = self.stage.play(Request { volume: sound.volume, reach: sound.reach, ..voice });
        } else {
            self.stage.play(request(sound, Life::Once));
        }
    }

    /// K1 0x0061a2d0.
    fn footstep(&mut self, step: Footstep) {
        // Whoever sneaks has soft shoes, which are the first row.
        let row = if step.stealthy { 0 } else { step.feet };
        let Some(feet) = self.stage.tables.feet.get(usize::from(row)).filter(|feet| !feet.rolls) else { return };
        let (steps, variance) = (feet.steps.get(usize::from(step.surface)), feet.variance);
        let Some(name) = steps.and_then(|steps| steps[self.stage.random.below(3) as usize]) else { return };
        let group = match step.maker {
            Maker { role: Role::Controlled, .. } => SoundGroup::PlayerStep,
            Maker { size: 1..=3, .. } => SoundGroup::CreatureStep,
            _ => SoundGroup::LargeStep,
        };
        let sound = sample(name, group, Life::Once, Some(step.place));
        self.stage.play(Request { pitch: variance.map(Pitch::Random), ..sound });
    }

    /// K1 0x00611470.
    fn call(&mut self, voice: Voice) {
        self.stage.stop(&mut self.calls.remove(&voice.speaker));
        let set = self.stage.tables.calls.get(usize::from(voice.set));
        let Some(name) = set.and_then(|set| *set.get(usize::from(voice.entry))?) else { return };
        let group = match voice.maker {
            Maker { role: Role::Controlled, .. } => SoundGroup::PlayerVoice,
            Maker { role: Role::Companion, .. } => SoundGroup::Speech,
            Maker { size: ..=3, .. } => SoundGroup::CreatureVoice,
            _ => SoundGroup::LargeVoice,
        };
        let key = self.stage.play(stream(Stream::Effect, name, group, Life::Held, Some(voice.place)));
        self.calls.extend(key.map(|key| (voice.speaker, key)));
    }

    /// K1 0x006a9920.
    fn bark(&mut self, speaker: ObjectId, bark: Option<Bark>) {
        match (bark, self.bark) {
            // Somebody else has begun to speak since then.
            (None, Some((other, _))) if other != speaker => return,
            (_, Some((_, key))) => self.stage.playing.stop(key),
            _ => {}
        }
        self.bark = bark.and_then(|Bark { name, place }| {
            let line = stream(Stream::Voice, name, SoundGroup::Bark, Life::Held, Some(place));
            Some((speaker, self.stage.play(Request { echoes: false, ..line })?))
        });
    }

    fn change_music(&mut self, change: MusicChange) {
        let (stage, score) = (&mut self.stage, &mut self.score);
        match change {
            MusicChange::Play(true) => score.play(stage),
            MusicChange::Play(false) => score.stop(stage),
            MusicChange::Fight(true) => score.fight(stage),
            MusicChange::Fight(false) => score.end_fight(stage),
            MusicChange::Day(track) => score.set_day(track, stage),
            MusicChange::Night(track) => score.set_night(track, stage),
            MusicChange::Battle(track) => score.set_battle(track, stage),
            MusicChange::Delay(milliseconds) => score.set_delay(milliseconds),
            MusicChange::Volume(volume) => {
                // K1 0x00547ef0
                self.volumes.music = volume;
                stage.playing.set_volumes(self.volumes);
                stage.playing.set_group_volume(SoundGroup::Music, (volume * 127.0) as u8);
            }
            MusicChange::Conversation(name) => {
                change_track(&mut self.conversation, name, SoundGroup::AreaLoop, Life::Held, FADE, stage);
            }
            MusicChange::Menu(name) => {
                change_track(&mut self.menu, name, SoundGroup::Music, Life::Repeating, FADE, stage);
            }
            MusicChange::Loading(name) => {
                change_track(&mut self.loading, name, SoundGroup::Music, Life::Repeating, 0, stage);
            }
        }
    }
}

/// Lets the old track fade and starts the new one.
fn change_track(
    key: &mut Option<Key>,
    name: Option<ResRef>,
    group: SoundGroup,
    life: Life,
    fade: u32,
    stage: &mut Stage,
) {
    if let Some(key) = key.take() {
        stage.playing.fade(key, fade);
    }
    *key = name.and_then(|name| stage.play(stream(Stream::Music, name, group, life, None)));
}

fn request(sound: Sound, life: Life) -> Request {
    Request {
        volume: sound.volume,
        reach: sound.reach,
        pitch: sound.variance.map(|variance| Pitch::Random(variance.clamp(0.0, 1.0))),
        ..sample(sound.name, sound.group, life, sound.place)
    }
}
