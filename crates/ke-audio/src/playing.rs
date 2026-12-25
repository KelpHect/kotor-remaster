use std::cmp::Reverse;

use ke_formats::Game;
use ke_frame::{Listener, Reach, SoundGroup, SoundMode, SoundSettings};
use ke_math::Vec3;

use crate::decoder::Decoder;
use crate::echo::Echoes;
use crate::file::Channels;
use crate::groups::{Groups, Volumes, is_held};
use crate::library::{Library, SoundFile, read};
use crate::mixer::{Desk, Level, Mixer, MovieFeed, RATE, mixer};
use crate::place;
use crate::random::Random;
use crate::walls::{Walls, kept_away};

/// How much of a placed sound the room echoes: the setting "Environment Effects Level" of K1.
const ECHO: f32 = 0.6;

/// How often it is measured what stands between the listener and a sound (K1 0x005d6ef0).
const WALLS_EVERY: u64 = millis(175);

/// Frames that are decoded in one go.
const CHUNK: usize = 1024;

/// How sounds with a place are shared between the ears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hearing {
    /// As the original does it, for speakers and headphones alike.
    #[default]
    Original,
    /// Only for headphones: as a head would hear it, so that ahead, behind and above can be told apart.
    Headphones,
}

/// How many frames are mixed in this time.
pub(crate) const fn millis(count: u32) -> u64 {
    count as u64 * (RATE / 1000) as u64
}

/// Where the games differ.
#[derive(Clone, Copy, Debug)]
struct Rules {
    /// How many short sounds with and without a place, and how many streams, play at once.
    placed: usize,
    flat: usize,
    streams: usize,
    /// How loud short sounds without a place are, beside the others.
    flat_volume: f32,
    /// What is left of music and background sound during a conversation.
    conversation: f32,
    /// Whether rooms have an echo. K2 reads which one, but never uses it.
    echoes: bool,
    /// How short sounds with a place are shared between the ears.
    place: fn(&Listener, Vec3, Reach, f32) -> Level,
}

impl Rules {
    const fn of(game: Game) -> Self {
        match game {
            // 0x005da8a0. The last two come from "2D3D Bias=1.50", which takes from sounds without a place what goes
            // over 1 (0x005db800).
            Game::K1 => Self {
                placed: 16,
                flat: 12,
                streams: 12,
                flat_volume: 0.5,
                conversation: 1.0,
                echoes: true,
                place: place::between_ears,
            },
            // 0x00797c31 and 0x007051c0; 0x00704d30.
            Game::K2 => Self {
                placed: 64,
                flat: 32,
                streams: 32,
                flat_volume: 1.0,
                conversation: 0.2,
                echoes: false,
                place: place::between_speakers,
            },
        }
    }
}

/// How long a sound stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Life {
    /// It plays once, whatever comes after it.
    Once,
    /// It plays once and belongs to somebody, so it gives way to others.
    Held,
    /// It repeats until it is stopped, and waits while it can't be heard.
    Repeating,
}

/// How far a short sound is from its recorded pitch. Streams always have it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pitch {
    /// By chance: up to this part higher, or half as much lower.
    Random(f32),
    /// This many times as high and fast.
    Fixed(f32),
}

/// A sound to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Request {
    pub file: SoundFile,
    pub group: SoundGroup,
    pub life: Life,
    /// Where it is heard, if not everywhere.
    pub place: Option<Vec3>,
    /// From 0 to 127.
    pub volume: u8,
    /// If not that of its group.
    pub reach: Option<Reach>,
    /// If not that of its group.
    pub pitch: Option<Pitch>,
    /// Whether the room echoes it.
    pub echoes: bool,
}

/// Names a sound that plays or waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Flat,
    Placed,
    Stream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Waiting,
    Playing {
        /// Its voice in the mixer.
        voice: u8,
        /// Which of the places for sounds of its kind it has.
        channel: usize,
        /// Whether it counts among the sounds of its group. One that got out of reach doesn't any more.
        counts: bool,
        motion: Motion,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Unstarted,
    Running,
    Paused,
}

#[derive(Debug)]
struct Sound {
    key: Key,
    request: Request,
    reach: Reach,
    /// The full level of its group when it was asked for.
    full: u8,
    rate: u32,
    decoder: Decoder,
    state: State,
    /// When it began to play or to wait, on a counter of its own.
    since: u64,
    /// When it began to fade, and for how long it does.
    fade: Option<(u64, u64)>,
    /// How much of it walls keep away, and when that was measured.
    hidden: f32,
    measured: u64,
    /// What the mixer was told last.
    level: Level,
    /// All of it is decoded.
    is_complete: bool,
}

impl Sound {
    fn kind(&self) -> Kind {
        self.request.kind()
    }

    /// The number of a sound that counts for its group.
    fn counts(&self) -> bool {
        matches!(self.state, State::Playing { counts: true, .. })
    }

    fn plays(&self) -> bool {
        self.state != State::Waiting
    }

    /// Decodes ahead, as far as there is room.
    fn feed(&mut self, desk: &mut Desk) {
        let State::Playing { voice, .. } = self.state else { return };
        let mut chunk = [[0.0; 2]; CHUNK];
        while !self.is_complete && desk.room(voice) >= CHUNK {
            let count = self.decoder.read(&mut chunk);
            desk.feed_frames(voice, &chunk[..count]);
            if count == CHUNK {
                continue;
            }
            if self.request.life == Life::Repeating {
                self.decoder.rewind();
            } else {
                desk.complete(voice);
                self.is_complete = true;
            }
        }
    }
}

impl Request {
    fn kind(&self) -> Kind {
        match self {
            Self { file: SoundFile { stream: Some(_), .. }, .. } => Kind::Stream,
            Self { place: Some(_), .. } => Kind::Placed,
            _ => Kind::Flat,
        }
    }
}

/// A value that changes in a straight line.
#[derive(Clone, Copy, Debug)]
struct Slide {
    from: f32,
    to: f32,
    since: u64,
    length: u64,
}

impl Slide {
    fn at(&self, now: u64) -> f32 {
        let share = (now - self.since).min(self.length) as f32 / self.length as f32;
        self.from + (self.to - self.from) * share
    }

    fn turn(&mut self, to: f32, now: u64) {
        if to != self.to {
            *self = Self { from: self.at(now), to, since: now, ..*self };
        }
    }
}

/// Everything that plays or waits, with the limits of the original on how much of it is heard.
pub(crate) struct Playing {
    rules: Rules,
    groups: Groups,
    volumes: Volumes,
    desk: Desk,
    walls: Option<Box<dyn Walls + Send>>,
    sounds: Vec<Sound>,
    count: u64,
    random: Random,
    listener: Listener,
    mode: SoundMode,
    /// How many frames were mixed by now.
    now: u64,
    /// How loud the background is in the room, and everything while the sound is turned off or on.
    ambience: Slide,
    sounding: Slide,
    in_conversation: bool,
    /// The room the listener is in, if it has an echo, and how rooms echo.
    room: u8,
    echoes: Echoes,
    hearing: Hearing,
}

/// What came of trying to start a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Started,
    /// There is no room for it, or nobody to hear it.
    Unheard,
    /// There is no room for it, and there is no sense in waiting.
    Lost,
}

impl Playing {
    /// Nothing plays yet. The mixer does what is decided here.
    pub fn new(game: Game, groups: Groups) -> (Self, Mixer) {
        let rules = Rules::of(game);
        // Some more are for sounds that are just dying away.
        let (desk, mixer) = mixer(rules.placed + rules.flat + rules.streams + 16);
        let steady = |length| Slide { from: 1.0, to: 1.0, since: 0, length };
        let this = Self {
            rules,
            groups,
            volumes: Volumes::from(&SoundSettings::default()),
            desk,
            walls: None,
            sounds: Vec::new(),
            count: 0,
            random: Random::new(1),
            listener: Listener { place: Vec3::ZERO, forward: Vec3::Y, up: Vec3::Z },
            mode: SoundMode::Playing,
            now: 0,
            ambience: steady(millis(1000)),
            sounding: steady(millis(500)),
            in_conversation: false,
            room: 0,
            echoes: Echoes::Original,
            hearing: Hearing::Original,
        };
        (this, mixer)
    }

    /// The feed for the sound of movies.
    pub fn movie(&self) -> MovieFeed {
        self.desk.movie()
    }

    /// Plays what comes through the feed of the movie.
    pub fn start_movie(&mut self, rate: u32) {
        self.desk.start_movie(rate, self.volumes.movie);
    }

    pub fn stop_movie(&mut self) {
        self.desk.stop_movie();
    }

    pub fn set_volumes(&mut self, volumes: Volumes) {
        self.volumes = volumes;
        self.desk.set_movie_volume(volumes.movie);
    }

    /// Changes the full level of sounds of a group that are asked for from now on.
    pub fn set_group_volume(&mut self, group: SoundGroup, volume: u8) {
        self.groups.set_volume(group, volume);
    }

    pub fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    pub fn set_walls(&mut self, walls: Option<Box<dyn Walls + Send>>) {
        self.walls = walls;
    }

    pub fn set_mode(&mut self, mode: SoundMode) {
        self.mode = mode;
        self.sounding.turn(if mode == SoundMode::Muted { 0.0 } else { 1.0 }, self.now);
    }

    /// Goes to a room: how loud the background is in it, and its echo, a row of `soundeax.2da`.
    pub fn set_room(&mut self, ambience: f32, environment: u8) {
        self.ambience.turn(ambience, self.now);
        // The first row and the last one, "no reverb", mean no echo, and so do all numbers after them (K1 0x005d66d0).
        self.room = if (1..=22).contains(&environment) { environment } else { 0 };
        self.enter_room();
    }

    pub fn set_hearing(&mut self, hearing: Hearing) {
        self.hearing = hearing;
    }

    pub fn set_echoes(&mut self, echoes: Echoes) {
        self.echoes = echoes;
        self.enter_room();
    }

    fn enter_room(&mut self) {
        let room = if self.has_echo() { self.room } else { 0 };
        self.desk.enter_room(room, self.echoes);
    }

    fn has_echo(&self) -> bool {
        self.room != 0 && (self.rules.echoes || self.echoes == Echoes::Rich)
    }

    pub fn set_conversation(&mut self, in_conversation: bool) {
        self.in_conversation = in_conversation;
    }

    /// Asks for a sound. Gives nothing when it isn't played and doesn't wait either.
    pub fn play(&mut self, request: Request, library: &dyn Library) -> Option<Key> {
        let kind = request.kind();
        let group = *self.groups.get(request.group);
        let reach = request.reach.unwrap_or(group.reach);
        let is_heard = !is_held(self.mode, request.group) && self.is_near(request.place, reach);
        if kind != Kind::Stream && request.life != Life::Repeating && !is_heard {
            return None;
        }
        let decoder = Decoder::new(read(library, request.file)?);
        let decoder = decoder.inspect_err(|error| ke_log::warn!("the sound {}: {error}", request.file.name)).ok()?;
        let info = decoder.info();
        // Miles places only sounds with one channel (K1 0x005db4d0).
        if info.frames == 0 || (kind == Kind::Placed && info.channels == Channels::Stereo) {
            return None;
        }
        let rate = match request.pitch.unwrap_or(Pitch::Random(group.variance)) {
            _ if kind == Kind::Stream => info.rate,
            Pitch::Fixed(times) => (info.rate as f32 * times) as u32,
            // K1 0x005db3d0
            Pitch::Random(variance) => {
                let most = info.rate as f32 * variance;
                match self.random.next() % 2 {
                    0 => info.rate - self.random.below((most * 0.5) as u32),
                    _ => info.rate + self.random.below(most as u32),
                }
            }
        };
        self.count += 1;
        let key = Key(self.count);
        self.sounds.push(Sound {
            key,
            request,
            reach,
            full: group.volume,
            rate,
            decoder,
            state: State::Waiting,
            since: self.count,
            fade: None,
            hidden: 0.0,
            measured: 0,
            level: Level::SILENT,
            is_complete: false,
        });
        let outcome = match kind {
            Kind::Stream => self.start_stream(key),
            _ => self.start_sample(key, group.gives_way),
        };
        match outcome {
            Outcome::Started => Some(key),
            Outcome::Unheard if request.life == Life::Repeating => Some(key),
            Outcome::Unheard | Outcome::Lost => {
                self.sounds.pop();
                None
            }
        }
    }

    /// Whether a sound plays or waits. One that played once isn't here any more when it is over.
    pub fn has(&self, key: Key) -> bool {
        self.sounds.iter().any(|sound| sound.key == key)
    }

    /// Ends all sounds that nobody holds.
    pub fn stop_unheld(&mut self) {
        let unheld = self.sounds.iter().filter(|sound| sound.request.life == Life::Once).map(|sound| sound.key);
        for key in unheld.collect::<Vec<_>>() {
            self.stop(key);
        }
    }

    /// Ends a sound.
    pub fn stop(&mut self, key: Key) {
        if let Some(index) = self.sounds.iter().position(|sound| sound.key == key) {
            let sound = self.sounds.swap_remove(index);
            if let State::Playing { voice, motion, .. } = sound.state {
                // A voice can only end after it began.
                if motion == Motion::Unstarted {
                    self.desk.start(voice, sound.rate, Level::SILENT);
                }
                self.desk.stop(voice);
            }
        }
    }

    /// Lets a stream fade for this many milliseconds and ends it. Other sounds end at once.
    pub fn fade(&mut self, key: Key, length: u32) {
        let now = self.now;
        match self.get(key) {
            Some(sound) if sound.kind() == Kind::Stream && sound.plays() && length > 0 => {
                sound.fade = Some((now, millis(length)));
            }
            _ => self.stop(key),
        }
    }

    pub fn set_place(&mut self, key: Key, place: Vec3) {
        if let Some(Sound { request: Request { place: Some(old), .. }, .. }) = self.get(key) {
            *old = place;
        }
    }

    pub fn set_volume(&mut self, key: Key, volume: u8) {
        if let Some(sound) = self.get(key) {
            sound.request.volume = volume;
        }
    }

    /// Plays a sound this many times as fast as it was recorded.
    pub fn set_pitch(&mut self, key: Key, times: f32) {
        if let Some(sound) = self.get(key) {
            sound.rate = (sound.decoder.info().rate as f32 * times) as u32;
            if let State::Playing { voice, .. } = sound.state {
                let rate = sound.rate;
                self.desk.set_rate(voice, rate);
            }
        }
    }

    /// How many frames were mixed by now.
    pub fn mixed(&self) -> u64 {
        self.desk.mixed()
    }

    /// How often a sound had to wait because it wasn't decoded in time.
    pub fn starved(&self) -> u64 {
        self.desk.starved()
    }

    /// Goes on to the present time: starts what waited, ends what is over, and decodes ahead.
    pub fn update(&mut self) {
        let now = self.mixed();
        self.now = now;
        let desk = &self.desk;
        self.sounds.retain(|sound| match sound.state {
            State::Playing { voice, .. } => desk.is_taken(voice),
            State::Waiting => true,
        });
        let keys: Vec<Key> = self.sounds.iter().map(|sound| sound.key).collect();
        for key in keys {
            self.follow(key);
        }

        let mut waiting: Vec<(Reverse<u64>, Key)> = Vec::new();
        waiting
            .extend(self.sounds.iter().filter(|sound| !sound.plays()).map(|sound| (Reverse(sound.since), sound.key)));
        waiting.sort_unstable_by_key(|(since, _)| *since);
        for (_, key) in waiting {
            self.try_again(key);
        }

        for index in 0..self.sounds.len() {
            // A sound that nobody holds is measured only when it starts (K1 0x005d88f0).
            let sound = &self.sounds[index];
            if sound.plays() && sound.request.life != Life::Once && now - sound.measured >= WALLS_EVERY {
                let hidden = self.hidden(sound);
                (self.sounds[index].hidden, self.sounds[index].measured) = (hidden, now);
            }
            let level = self.level(&self.sounds[index]);
            let is_held = self.is_held(&self.sounds[index]);
            let sound = &mut self.sounds[index];
            let State::Playing { voice, motion, .. } = &mut sound.state else { continue };
            match motion {
                Motion::Unstarted if !is_held => {
                    self.desk.start(*voice, sound.rate, level);
                    *motion = Motion::Running;
                }
                Motion::Running if is_held => {
                    self.desk.pause(*voice);
                    *motion = Motion::Paused;
                }
                Motion::Paused if !is_held => {
                    self.desk.resume(*voice);
                    *motion = Motion::Running;
                }
                _ => {}
            }
            if level != sound.level && *motion != Motion::Unstarted {
                self.desk.set_level(*voice, level);
            }
            sound.level = level;
            sound.feed(&mut self.desk);
        }
        self.desk.flush();
    }

    /// Ends a sound that got out of reach, has faded or is held by the mode, or lets it wait.
    fn follow(&mut self, key: Key) {
        let now = self.now;
        let Some(index) = self.sounds.iter().position(|sound| sound.key == key) else { return };
        let sound = &self.sounds[index];
        let (is_near, is_held) = (self.is_near(sound.request.place, sound.reach), self.is_held(sound));
        let sound = &mut self.sounds[index];
        let State::Playing { counts, .. } = &mut sound.state else { return };
        if sound.fade.is_some_and(|(since, length)| now - since >= length) {
            self.stop(key);
            return;
        }
        match (sound.request.kind(), sound.request.life) {
            // A stream stands still and goes on later.
            (Kind::Stream, _) if is_held => {}
            (Kind::Stream, Life::Repeating) if !is_near => self.rest(key),
            (Kind::Stream, _) => {}
            // The original forgets short sounds when it holds them (K1 0x005d9590).
            (_, Life::Repeating) if is_held || !is_near => self.rest(key),
            (_, Life::Held) if is_held || !is_near => self.stop(key),
            (_, Life::Once) if is_held => self.stop(key),
            (_, Life::Once) if !is_near => *counts = false,
            _ => {}
        }
    }

    /// Lets a sound that repeats wait. It starts from its beginning later.
    fn rest(&mut self, key: Key) {
        self.count += 1;
        let count = self.count;
        let Some(sound) = self.get(key) else { return };
        let State::Playing { voice, motion, .. } = sound.state else { return };
        (sound.state, sound.since, sound.fade, sound.is_complete) = (State::Waiting, count, None, false);
        sound.decoder.rewind();
        if motion == Motion::Unstarted {
            self.desk.start(voice, RATE, Level::SILENT);
        }
        self.desk.stop(voice);
    }

    fn try_again(&mut self, key: Key) {
        let Some(sound) = self.sounds.iter().find(|sound| sound.key == key) else { return };
        if sound.plays() || self.is_held(sound) || !self.is_near(sound.request.place, sound.reach) {
            return;
        }
        if sound.kind() != Kind::Stream {
            self.start_sample(key, false);
        } else if !self.is_full(sound.request.group) && self.streams() < self.rules.streams {
            self.start_stream(key);
        }
    }

    /// K1 0x005db4d0.
    fn start_sample(&mut self, key: Key, may_push: bool) -> Outcome {
        let Some(sound) = self.sounds.iter().find(|sound| sound.key == key) else { return Outcome::Lost };
        let (kind, group, place, reach) = (sound.kind(), sound.request.group, sound.request.place, sound.reach);
        if self.is_held(sound) || !self.is_near(place, reach) {
            return Outcome::Unheard;
        }
        if self.is_full(group) {
            if !may_push {
                return Outcome::Unheard;
            }
            // The newest one of the group makes room, but only if it belongs to somebody. One that nobody holds plays on
            // beside the new one, however many there are (K1 0x005d7fe0).
            let counted = self.sounds.iter().filter(|sound| sound.counts() && sound.kind() != Kind::Stream);
            let newest = counted.filter(|sound| sound.request.group == group).max_by_key(|sound| sound.since);
            if let Some(newest) = newest.filter(|sound| sound.request.life != Life::Once) {
                self.give_way(newest.key);
            }
        }
        let count = if kind == Kind::Placed { self.rules.placed } else { self.rules.flat };
        let taken = |channel: usize| {
            self.sounds.iter().find(|sound| {
                sound.kind() == kind && matches!(sound.state, State::Playing { channel: other, .. } if other == channel)
            })
        };
        if let Some(channel) = (0..count).find(|channel| taken(*channel).is_none()) {
            return self.start(key, channel);
        }
        // The least important one gives way, if it is less important than this one (K1 0x005d8eb0, 0x005d8ff0).
        let least = (0..count)
            .filter_map(|channel| Some((channel, taken(channel)?)))
            .max_by_key(|(channel, sound)| (self.groups.get(sound.request.group).priority, Reverse(*channel)));
        match least {
            Some((channel, least)) if self.priority(least) > self.groups.get(group).priority => {
                self.give_way(least.key);
                self.start(key, channel)
            }
            _ => Outcome::Unheard,
        }
    }

    /// K1 0x005dca30, K2 0x0070c0c0.
    fn start_stream(&mut self, key: Key) -> Outcome {
        let Some(sound) = self.sounds.iter().find(|sound| sound.key == key) else { return Outcome::Lost };
        let Request { group, life, place, .. } = sound.request;
        let reach = sound.reach;
        if self.is_full(group) {
            if !self.groups.get(group).gives_way {
                return Outcome::Unheard;
            }
            let streams = self.sounds.iter().filter(|sound| sound.kind() == Kind::Stream && sound.plays());
            let newest = streams.filter(|sound| sound.request.group == group).max_by_key(|sound| sound.since);
            if let Some(newest) = newest {
                self.give_way(newest.key);
            }
        }
        if life == Life::Repeating && !self.is_near(place, reach) {
            return Outcome::Unheard;
        }
        if self.streams() >= self.rules.streams {
            // Only a stream that repeats gives way to one of another group (K1 0x005d8470).
            let repeating = self.sounds.iter().filter(|sound| sound.kind() == Kind::Stream && sound.plays());
            let repeating = repeating.filter(|sound| sound.request.life == Life::Repeating);
            match repeating.max_by_key(|sound| (self.priority(sound), sound.since)) {
                Some(least) if self.priority(least) > self.groups.get(group).priority => self.give_way(least.key),
                _ => return Outcome::Lost,
            }
        }
        self.start(key, 0)
    }

    fn start(&mut self, key: Key, channel: usize) -> Outcome {
        let Some(voice) = self.desk.take_voice() else { return Outcome::Lost };
        self.count += 1;
        let (count, now) = (self.count, self.now);
        let hidden = self.sounds.iter().find(|sound| sound.key == key).map_or(0.0, |sound| self.hidden(sound));
        if let Some(sound) = self.sounds.iter_mut().find(|sound| sound.key == key) {
            sound.state = State::Playing { voice, channel, counts: true, motion: Motion::Unstarted };
            (sound.since, sound.hidden, sound.measured) = (count, hidden, now);
            sound.feed(&mut self.desk);
        }
        Outcome::Started
    }

    fn give_way(&mut self, key: Key) {
        match self.get(key) {
            Some(sound) if sound.request.life == Life::Repeating => self.rest(key),
            _ => self.stop(key),
        }
    }

    fn get(&mut self, key: Key) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|sound| sound.key == key)
    }

    fn priority(&self, sound: &Sound) -> u8 {
        self.groups.get(sound.request.group).priority
    }

    fn streams(&self) -> usize {
        self.sounds.iter().filter(|sound| sound.kind() == Kind::Stream && sound.plays()).count()
    }

    fn is_full(&self, group: SoundGroup) -> bool {
        let count = self.sounds.iter().filter(|sound| sound.request.group == group && sound.counts()).count();
        count >= self.groups.get(group).most.into()
    }

    fn is_near(&self, place: Option<Vec3>, reach: Reach) -> bool {
        place.is_none_or(|place| place.distance(self.listener.place) <= reach.far)
    }

    fn is_held(&self, sound: &Sound) -> bool {
        // The music of K1's dark ending goes on through the movie after it (K1 0x005dc3c0).
        is_held(self.mode, sound.request.group) && sound.request.file.name.as_str() != "evil_ending"
    }

    fn hidden(&self, sound: &Sound) -> f32 {
        match (&self.walls, sound.request.place) {
            (Some(walls), Some(place)) => kept_away(&**walls, place, self.listener.place),
            _ => 0.0,
        }
    }

    /// How loud a sound is now (K1 0x005db800 and 0x005dc930, K2 0x0070fdc0 and 0x0070dfe0).
    fn level(&self, sound: &Sound) -> Level {
        let Request { group, volume, .. } = sound.request;
        let kind = sound.kind();
        let volume = match sound.fade {
            Some((since, length)) => volume - (f64::from(volume) * (self.now - since) as f64 / length as f64) as u8,
            None => volume,
        };
        let background = match group {
            SoundGroup::AreaLoop => self.ambience.at(self.now),
            SoundGroup::Once if kind != Kind::Placed => self.ambience.at(self.now),
            _ => 1.0,
        };
        let (full, volume) = (f32::from(sound.full), f32::from(volume));
        let setting = self.volumes.of(group) * self.sounding.at(self.now);
        let level = match kind {
            Kind::Stream => full * setting / 127.0 * (volume * background).trunc() / 127.0,
            _ => (full * volume * background / 127.0).trunc() / 127.0 * setting,
        };
        let conversation = if self.in_conversation { self.rules.conversation } else { 1.0 };
        let level = match (kind, group) {
            (Kind::Flat, _) => level * self.rules.flat_volume,
            (Kind::Stream, SoundGroup::Stinger | SoundGroup::Music | SoundGroup::AreaLoop | SoundGroup::PlacedLoop) => {
                level * conversation
            }
            _ => level,
        };
        let heard = match (kind, sound.request.place) {
            (Kind::Placed, Some(place)) => (self.rules.place)(&self.listener, place, sound.reach, sound.hidden),
            (Kind::Stream, Some(place)) => place::stream(&self.listener, place, sound.reach, sound.hidden),
            _ => Level { ears: [1.0; 2], ..Level::SILENT },
        };
        let heard = match sound.request.place {
            Some(place) if self.hearing == Hearing::Headphones && heard.room > 0.0 => {
                place::for_headphones(heard, &self.listener, place)
            }
            _ => heard,
        };
        let echo = if self.has_echo() && sound.request.echoes { ECHO } else { 0.0 };
        Level { ears: heard.ears.map(|ear| ear * level), room: heard.room * level * echo, toward: heard.toward }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use ke_formats::{ReadError, ResRef, Stream};

    use super::*;
    use crate::file::tests::wave;
    use ke_frame::ObjectId;

    use crate::groups::tests::groups;
    use crate::walls::{Barrier, Hit};

    /// Sounds made up by a test.
    #[derive(Default)]
    pub(crate) struct MadeUp(HashMap<ResRef, Vec<u8>>);

    impl MadeUp {
        /// A sound at the rate of the mixer.
        pub fn add(&mut self, name: &str, samples: impl IntoIterator<Item = f32>) {
            let samples = samples.into_iter().flat_map(|sample| ((sample * 32768.0) as i16).to_le_bytes());
            self.0.insert(ResRef::new(name).expect("a name"), wave(1, 1, RATE, 2, 16, &samples.collect::<Vec<u8>>()));
        }
    }

    impl Library for MadeUp {
        fn sound(&self, file: SoundFile) -> Result<Option<Vec<u8>>, ReadError> {
            Ok(self.0.get(&file.name).cloned())
        }
    }

    /// Seconds of a steady level, which are easy to tell apart when they are added up.
    fn library() -> MadeUp {
        let mut library = MadeUp::default();
        for (name, level) in [("half", 0.5), ("quarter", 0.25), ("eighth", 0.125), ("sixteenth", 0.0625)] {
            library.add(name, [level; 2 * RATE as usize]);
        }
        library.add("steps", (0..RATE).map(|time| time as f32 / RATE as f32 / 2.0));
        library.add("short", [0.5; 480]);
        library
    }

    fn sound(name: &str, group: SoundGroup, life: Life) -> Request {
        let file = SoundFile { name: ResRef::new(name).expect("a name"), stream: None };
        Request { file, group, life, place: None, volume: 127, reach: None, pitch: None, echoes: true }
    }

    fn stream(name: &str, group: SoundGroup, life: Life) -> Request {
        let request = sound(name, group, life);
        Request { file: SoundFile { stream: Some(Stream::Effect), ..request.file }, ..request }
    }

    fn at(request: Request, x: f32, y: f32) -> Request {
        Request { place: Some(Vec3::new(x, y, 0.0)), ..request }
    }

    struct Test {
        playing: Playing,
        mixer: Mixer,
        library: MadeUp,
    }

    impl Test {
        fn new(game: Game, rows: &[(SoundGroup, [u32; 6])]) -> Self {
            let (mut playing, mixer) = Playing::new(game, groups(rows));
            playing.set_volumes(Volumes { music: 1.0, voice: 1.0, effects: 1.0, movie: 1.0 });
            Self { playing, mixer, library: library() }
        }

        fn play(&mut self, request: Request) -> Option<Key> {
            self.playing.play(request, &self.library)
        }

        fn run(&mut self, milliseconds: u32) -> Vec<[f32; 2]> {
            let mut out = Vec::new();
            for _ in 0..milliseconds.div_ceil(10) {
                self.playing.update();
                let mut block = [[0.0; 2]; 480];
                self.mixer.mix(&mut block);
                out.extend(block);
            }
            out
        }

        /// What is heard on the left after a moment.
        fn heard(&mut self) -> f32 {
            self.run(30).last().map_or(0.0, |[left, _]| (left * 10_000.0).round() / 10_000.0)
        }

        fn walk_to(&mut self, x: f32, y: f32) {
            self.playing.set_listener(Listener { place: Vec3::new(x, y, 0.0), forward: Vec3::Y, up: Vec3::Z });
        }
    }

    #[test]
    fn levels_are_cut_to_whole_steps_and_follow_the_settings() {
        // Of 100 and 50 steps 39 are left, of 127.
        let mut test = Test::new(Game::K2, &[(SoundGroup::Scripted, [0, 100, 9, 0, 1, 2])]);
        let volumes = Volumes { effects: 0.5, ..test.playing.volumes };
        test.playing.set_volumes(volumes);
        test.play(Request { volume: 50, ..sound("half", SoundGroup::Scripted, Life::Once) }).expect("it plays");
        assert_eq!(test.heard(), (0.5_f32 * 39.0 / 127.0 * 0.5 * 10_000.0).round() / 10_000.0);
        // Streams multiply without that.
        let mut test = Test::new(Game::K2, &[(SoundGroup::Speech, [0, 100, 9, 0, 1, 2])]);
        test.play(Request { volume: 50, ..stream("half", SoundGroup::Speech, Life::Once) }).expect("it plays");
        assert_eq!(test.heard(), (0.5_f32 * 100.0 / 127.0 * 50.0 / 127.0 * 10_000.0).round() / 10_000.0);
    }

    #[test]
    fn the_first_game_halves_short_sounds_without_a_place() {
        for (game, level) in [(Game::K1, 0.25), (Game::K2, 0.5)] {
            let mut test = Test::new(game, &[]);
            test.play(sound("half", SoundGroup::Interface, Life::Once)).expect("it plays");
            assert_eq!(test.heard(), level);
            test.play(stream("quarter", SoundGroup::Speech, Life::Once)).expect("it plays");
            assert_eq!(test.heard(), level + 0.25);
        }
    }

    #[test]
    fn a_full_group_turns_new_sounds_away() {
        let mut test = Test::new(Game::K2, &[(SoundGroup::Spell, [5, 127, 1, 0, 10, 20])]);
        let first = test.play(sound("half", SoundGroup::Spell, Life::Once)).expect("it plays");
        assert_eq!(test.play(sound("quarter", SoundGroup::Spell, Life::Once)), None);
        let waiting = test.play(sound("eighth", SoundGroup::Spell, Life::Repeating)).expect("it waits");
        test.play(sound("sixteenth", SoundGroup::Combat, Life::Once)).expect("other groups have room");
        assert_eq!(test.heard(), 0.5625);
        test.playing.stop(first);
        assert_eq!(test.heard(), 0.1875);
        assert!(test.playing.has(waiting) && !test.playing.has(first));
    }

    #[test]
    fn a_group_that_gives_way_ends_its_newest_sound_only_if_somebody_holds_it() {
        let mut test = Test::new(Game::K2, &[(SoundGroup::Interface, [5, 127, 2, 1, 10, 20])]);
        test.play(sound("half", SoundGroup::Interface, Life::Held)).expect("it plays");
        let newest = test.play(sound("quarter", SoundGroup::Interface, Life::Held)).expect("it plays");
        test.play(sound("eighth", SoundGroup::Interface, Life::Once)).expect("it plays");
        assert!(!test.playing.has(newest));
        assert_eq!(test.heard(), 0.625);
        test.play(sound("sixteenth", SoundGroup::Interface, Life::Once)).expect("it plays");
        assert_eq!(test.heard(), 0.6875, "a sound that nobody holds plays on");
    }

    #[test]
    fn the_least_important_sound_gives_its_place_to_a_more_important_one() {
        let mut test = Test::new(Game::K1, &[]);
        test.play(sound("half", SoundGroup::CreatureStep, Life::Once)).expect("it plays");
        let loop_ = test.play(sound("quarter", SoundGroup::Once, Life::Repeating)).expect("it plays");
        for _ in 0..10 {
            test.play(Request { volume: 0, ..sound("half", SoundGroup::Combat, Life::Once) }).expect("it plays");
        }
        assert_eq!(test.heard(), 0.375);
        assert_eq!(test.play(sound("eighth", SoundGroup::Once, Life::Once)), None, "as unimportant as the last");
        test.play(sound("eighth", SoundGroup::Spell, Life::Once)).expect("it pushes the loop aside");
        assert_eq!(test.heard(), 0.3125);
        assert!(test.playing.has(loop_), "the loop waits");
        test.play(sound("sixteenth", SoundGroup::Spell, Life::Once)).expect("it ends the step");
        assert_eq!(test.heard(), 0.0938);
        // Sounds with a place have channels of their own.
        test.play(at(sound("half", SoundGroup::Default, Life::Once), -1.0, 0.0)).expect("it plays");
        assert_eq!(test.heard(), 0.5938);
    }

    #[test]
    fn only_streams_that_repeat_make_room_for_streams() {
        let mut test = Test::new(Game::K1, &[]);
        let quiet = |group, life| Request { volume: 0, ..stream("half", group, life) };
        for _ in 0..11 {
            test.play(quiet(SoundGroup::Bark, Life::Once)).expect("it plays");
        }
        let area = test.play(stream("quarter", SoundGroup::AreaLoop, Life::Repeating)).expect("it plays");
        assert_eq!(test.heard(), 0.25);
        assert_eq!(test.play(stream("half", SoundGroup::PlacedLoop, Life::Repeating)), None, "it doesn't even wait");
        test.play(stream("eighth", SoundGroup::Music, Life::Once)).expect("it plays");
        assert_eq!(test.heard(), 0.125);
        assert!(test.playing.has(area));
        assert_eq!(test.play(stream("half", SoundGroup::Stinger, Life::Once)), None, "nothing repeats any more");
    }

    #[test]
    fn a_full_group_of_streams_cuts_off_its_newest() {
        let mut test = Test::new(Game::K1, &[(SoundGroup::PlayerVoice, [8, 127, 1, 1, 5, 20])]);
        let first = test.play(stream("half", SoundGroup::PlayerVoice, Life::Once)).expect("it plays");
        test.play(stream("quarter", SoundGroup::PlayerVoice, Life::Once)).expect("it plays");
        assert!(!test.playing.has(first));
        assert_eq!(test.heard(), 0.25);
    }

    #[test]
    fn what_repeats_waits_for_the_listener_and_starts_from_its_beginning() {
        for request in
            [sound("steps", SoundGroup::Room, Life::Repeating), stream("steps", SoundGroup::Room, Life::Repeating)]
        {
            let mut test = Test::new(Game::K1, &[]);
            let place = |request| at(request, 30.0, 0.0);
            assert_eq!(test.play(place(sound("half", SoundGroup::Room, Life::Once))), None, "it is too far away");
            let key = test.play(place(request)).expect("it waits");
            assert_eq!(test.heard(), 0.0);
            test.walk_to(29.0, 0.0);
            let near = test.run(500);
            assert!(near[480][1] < 0.01 && near[23_000][1] > 0.2, "it begins softly and grows");
            test.walk_to(0.0, 0.0);
            assert_eq!(test.heard(), 0.0);
            test.walk_to(29.0, 0.0);
            assert!(test.run(20)[900][1] < 0.02, "it starts over");
            assert!(test.playing.has(key));
        }
    }

    #[test]
    fn a_sound_left_behind_plays_on_but_makes_room_in_its_group() {
        let mut test = Test::new(Game::K1, &[(SoundGroup::Spell, [5, 127, 1, 0, 10, 20])]);
        let left = test.play(at(sound("half", SoundGroup::Spell, Life::Once), 0.0, 5.0)).expect("it plays");
        test.walk_to(100.0, 0.0);
        assert_eq!(test.heard(), 0.0);
        let near = test.play(at(sound("half", SoundGroup::Spell, Life::Once), 100.0, 5.0)).expect("there is room");
        assert!(test.playing.has(left) && test.playing.has(near));
    }

    #[test]
    fn what_repeats_has_no_seam() {
        let mut test = Test::new(Game::K2, &[]);
        test.library.add("wave", (0..777).map(|time| (time as f32 / 777.0 - 0.5) / 2.0));
        test.play(stream("wave", SoundGroup::AreaLoop, Life::Repeating)).expect("it plays");
        let out = test.run(1000);
        assert!(out.iter().enumerate().all(|(time, frame)| *frame == out[time % 777]));
        assert!(out[776][0] > 0.24 && out[777][0] == -0.25);
    }

    #[test]
    fn sounds_with_two_channels_have_no_place() {
        let mut test = Test::new(Game::K1, &[]);
        test.library.0.insert(ResRef::new("wide").expect("a name"), wave(1, 2, RATE, 4, 16, &[1; 4000]));
        assert_eq!(test.play(at(sound("wide", SoundGroup::Spell, Life::Once), 1.0, 0.0)), None);
        assert!(test.play(sound("wide", SoundGroup::Spell, Life::Once)).is_some());
        assert!(test.play(at(stream("wide", SoundGroup::Spell, Life::Once), 1.0, 0.0)).is_some());
        assert_eq!(test.play(sound("nothing", SoundGroup::Spell, Life::Repeating)), None);
    }

    #[test]
    fn pitch_varies_more_upwards_than_downwards() {
        let mut test = Test::new(Game::K2, &[]);
        let mut rates = Vec::new();
        for _ in 0..600 {
            let request = Request { pitch: Some(Pitch::Random(0.3)), ..sound("half", SoundGroup::Combat, Life::Once) };
            let key = test.play(request).expect("it plays");
            rates.extend(test.playing.sounds.iter().map(|sound| sound.rate));
            test.playing.stop(key);
            test.run(20);
        }
        let (lowest, highest) = (rates.iter().min().expect("one"), rates.iter().max().expect("one"));
        assert!((RATE - 7200..RATE - 6800).contains(lowest), "{lowest}");
        assert!((RATE + 13_800..RATE + 14_400).contains(highest), "{highest}");

        let fixed = Request { pitch: Some(Pitch::Fixed(1.5)), ..sound("steps", SoundGroup::Combat, Life::Held) };
        let key = test.play(fixed).expect("it plays");
        let out = test.run(500);
        assert!((out[10_000][0] - 15_000.0 / 48_000.0 / 2.0).abs() < 1e-3);
        test.playing.set_pitch(key, 0.5);
        let out = test.run(100);
        assert!((out[4000][0] - (36_000.0 + 2000.0) / 48_000.0 / 2.0).abs() < 1e-3, "it goes on from its place");
    }

    #[test]
    fn streams_fade_and_other_sounds_end_at_once() {
        let mut test = Test::new(Game::K2, &[]);
        let key = test.play(stream("half", SoundGroup::Music, Life::Held)).expect("it plays");
        test.heard();
        test.playing.fade(key, 1000);
        test.run(500);
        assert!((test.heard() - 0.5 * (1.0 - 0.525)).abs() < 0.01);
        test.run(500);
        assert_eq!(test.heard(), 0.0);
        assert!(!test.playing.has(key));
        let key = test.play(sound("half", SoundGroup::Once, Life::Held)).expect("it plays");
        test.playing.fade(key, 1000);
        assert_eq!(test.heard(), 0.0);
    }

    #[test]
    fn a_pause_holds_streams_and_ends_short_sounds() {
        let mut test = Test::new(Game::K2, &[]);
        test.play(stream("eighth", SoundGroup::Music, Life::Repeating)).expect("it plays");
        test.play(stream("steps", SoundGroup::Speech, Life::Once)).expect("it plays");
        let short = test.play(sound("sixteenth", SoundGroup::Combat, Life::Once)).expect("it plays");
        let hum = test.play(sound("quarter", SoundGroup::PlayerLoop, Life::Repeating)).expect("it plays");
        let before = test.run(100)[4799][0] - 0.4375;
        test.playing.set_mode(SoundMode::Paused);
        assert_eq!(test.heard(), 0.125);
        assert!(!test.playing.has(short) && test.playing.has(hum));
        assert_eq!(test.play(sound("half", SoundGroup::Combat, Life::Once)), None);
        test.play(stream("half", SoundGroup::CreatureVoice, Life::Once)).expect("it will begin later");
        assert_eq!(test.heard(), 0.125);
        test.playing.set_mode(SoundMode::Playing);
        let after = test.run(100)[4799][0] - 0.875;
        // The line goes on 10 ms after where it was, the time in which it got silent.
        let steps = |level: f32| level * 2.0 * RATE as f32;
        assert!((steps(after) - steps(before) - 4800.0 - 480.0).abs() < 20.0, "{} to {}", steps(before), steps(after));
    }

    #[test]
    fn sound_is_turned_off_and_on_in_half_a_second() {
        let mut test = Test::new(Game::K2, &[]);
        test.play(stream("half", SoundGroup::Music, Life::Repeating)).expect("it plays");
        test.heard();
        test.playing.set_mode(SoundMode::Muted);
        test.run(220);
        assert!((test.heard() - 0.25).abs() < 0.02);
        test.run(300);
        assert_eq!(test.heard(), 0.0);
        test.playing.set_mode(SoundMode::Playing);
        test.run(600);
        assert_eq!(test.heard(), 0.5);
    }

    #[test]
    fn rooms_and_conversations_turn_the_background_down() {
        let mut test = Test::new(Game::K2, &[]);
        test.play(stream("half", SoundGroup::AreaLoop, Life::Repeating)).expect("it plays");
        test.play(stream("quarter", SoundGroup::Speech, Life::Once)).expect("it plays");
        test.playing.set_room(0.5, 0);
        test.run(470);
        assert!((test.heard() - 0.625).abs() < 0.01, "half way after half a second");
        test.run(600);
        let half = (127.0_f32 * 0.5).trunc() / 127.0 * 0.5;
        assert!((test.heard() - 0.25 - half).abs() < 1e-3);
        test.playing.set_conversation(true);
        assert!((test.heard() - 0.25 - half * 0.2).abs() < 1e-3);
    }

    #[test]
    fn only_rooms_with_an_echo_echo_placed_sounds() {
        let mut test = Test::new(Game::K1, &[]);
        let placed = at(sound("half", SoundGroup::Spell, Life::Once), 1.0, 0.0);
        test.play(placed).expect("it plays");
        test.play(Request { echoes: false, ..placed }).expect("it plays");
        test.play(sound("half", SoundGroup::Spell, Life::Once)).expect("it plays");
        let rooms = |test: &mut Test| {
            test.run(10);
            test.playing.sounds.iter().map(|sound| sound.level.room).collect::<Vec<_>>()
        };
        assert_eq!(rooms(&mut test), [0.0; 3]);
        test.playing.set_room(1.0, 12);
        assert_eq!(rooms(&mut test), [0.6, 0.0, 0.0]);
        for environment in [0, 23, 60] {
            test.playing.set_room(1.0, environment);
            assert_eq!(rooms(&mut test), [0.0; 3], "{environment} is no echo");
        }
        // K2 has no echo unless the player wants the better one.
        let mut test = Test::new(Game::K2, &[]);
        test.play(placed).expect("it plays");
        test.playing.set_room(1.0, 12);
        assert_eq!(rooms(&mut test), [0.0]);
        test.playing.set_echoes(Echoes::Rich);
        assert_eq!(rooms(&mut test), [0.6]);
    }

    #[test]
    fn headphones_hear_a_sound_from_the_right_earlier_on_the_right() {
        for game in [Game::K1, Game::K2] {
            let mut test = Test::new(game, &[]);
            test.playing.set_hearing(Hearing::Headphones);
            test.play(at(sound("half", SoundGroup::Spell, Life::Once), 2.0, 0.0)).expect("it plays");
            let out = test.run(10);
            let first = |ear: usize| out.iter().position(|frame| frame[ear].abs() > 1e-3).expect("it is heard");
            assert_eq!(first(1), 0);
            assert!((25..35).contains(&first(0)), "{} frames later", first(0));
            // A steady level goes around the head, so both ears hear the same after a moment.
            let [left, right] = test.run(200)[9000];
            assert!((left - right).abs() < 1e-3 && left > 0.2, "{left} and {right}");
            // Sounds without a place have no direction.
            let mut test = Test::new(game, &[]);
            test.playing.set_hearing(Hearing::Headphones);
            test.play(sound("half", SoundGroup::Spell, Life::Once)).expect("it plays");
            assert!(test.run(10).iter().all(|frame| frame[0] == frame[1] && frame[0] > 0.2));
        }
    }

    #[test]
    fn walls_are_measured_again_only_for_sounds_that_somebody_holds() {
        struct Curtain;
        impl Walls for Curtain {
            fn first_hit(&self, from: Vec3, to: Vec3, _: Option<ObjectId>) -> Option<Hit> {
                (from.x * to.x < 0.0).then_some(Hit { place: Vec3::ZERO, barrier: Barrier::Wall })
            }
        }
        let mut test = Test::new(Game::K1, &[]);
        test.playing.set_walls(Some(Box::new(Curtain)));
        test.walk_to(-1.0, 0.0);
        test.play(at(sound("half", SoundGroup::Spell, Life::Once), 1.0, 0.0)).expect("it plays");
        test.play(at(sound("half", SoundGroup::Spell, Life::Repeating), 1.0, 0.0)).expect("it plays");
        test.walk_to(0.5, 0.0);
        let hidden = |test: &mut Test| test.playing.sounds.iter().map(|sound| sound.hidden).collect::<Vec<_>>();
        test.run(100);
        assert_eq!(hidden(&mut test), [0.4, 0.4]);
        test.run(100);
        assert_eq!(hidden(&mut test), [0.4, 0.0]);
    }
}
