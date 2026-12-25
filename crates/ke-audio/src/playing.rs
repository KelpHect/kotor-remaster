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

/// Whether a sound was just asked for or has waited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    First,
    Again,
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

/// A sound that was asked for.
#[derive(Debug)]
struct Sound {
    key: Key,
    request: Request,
    reach: Reach,
    /// The full level of its group when it was asked for.
    full: u8,
    /// How fast it plays. This is chosen when its file is opened for the first time.
    rate: Option<u32>,
    /// When it began to play or to wait, on a counter of its own.
    since: u64,
    /// Nothing while it waits.
    playback: Option<Playback>,
}

/// What a sound has while it plays.
#[derive(Debug)]
struct Playback {
    decoder: Decoder,
    /// All of it is decoded.
    is_complete: bool,
    /// Its voice in the mixer.
    voice: u8,
    /// Which of the places for sounds of its kind it has.
    channel: usize,
    /// Whether it counts among the sounds of its group. One that got out of reach doesn't any more.
    counts: bool,
    motion: Motion,
    /// When it began to fade, and for how long it does.
    fade: Option<(u64, u64)>,
    /// How much of it walls keep away, and when that was measured.
    hidden: f32,
    measured: u64,
    /// What the mixer was told last.
    level: Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Unstarted,
    Running,
    Paused,
}

impl Sound {
    fn kind(&self) -> Kind {
        self.request.kind()
    }

    fn is_near(&self, listener: &Listener) -> bool {
        self.request.place.is_none_or(|place| place.distance(listener.place) <= self.reach.far)
    }

    /// Opens its file. What is wrong with it is said in the log.
    fn open(&self, library: &dyn Library) -> Option<Decoder> {
        let decoder = Decoder::new(read(library, self.request.file)?);
        let decoder =
            decoder.inspect_err(|error| ke_log::warn!("the sound {}: {error}", self.request.file.name)).ok()?;
        let info = decoder.info();
        // Miles places only sounds with one channel (K1 0x005db4d0).
        let is_wide = self.kind() == Kind::Placed && info.channels == Channels::Stereo;
        (info.frames > 0 && !is_wide).then_some(decoder)
    }
}

impl Playback {
    /// Decodes ahead, as far as there is room.
    fn feed(&mut self, life: Life, desk: &mut Desk) {
        let mut chunk = [[0.0; 2]; CHUNK];
        while !self.is_complete && desk.room(self.voice) >= CHUNK {
            let count = self.decoder.read(&mut chunk);
            desk.feed_frames(self.voice, &chunk[..count]);
            if count == CHUNK {
                continue;
            }
            if life == Life::Repeating {
                self.decoder.rewind();
            } else {
                desk.complete(self.voice);
                self.is_complete = true;
            }
        }
    }

    fn end(self, desk: &mut Desk) {
        // A voice can only end after it began.
        if self.motion == Motion::Unstarted {
            desk.start(self.voice, RATE, Level::SILENT);
        }
        desk.stop(self.voice);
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

/// What becomes of the others when a sound wants to play.
struct Opening {
    /// Which of the places for sounds of its kind it gets, if there is one and somebody hears it.
    channel: Option<usize>,
    /// Who has to go, even if the new sound gets no place then.
    leaving: [Option<Key>; 2],
}

/// Why a sound isn't played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// There is no room for it now, or nobody to hear it.
    Unheard,
    /// It can't be played at all, or there is no sense in waiting.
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
        let group = self.groups.get(request.group);
        let (reach, full) = (request.reach.unwrap_or(group.reach), group.volume);
        let key = Key(self.next());
        let mut sound = Sound { key, request, reach, full, rate: None, since: 0, playback: None };
        match self.start(&mut sound, Attempt::First, library) {
            Ok(()) => {}
            // It waits from now on, and is newer than the one that has left for it.
            Err(Refusal::Unheard) if request.life == Life::Repeating => sound.since = self.next(),
            Err(_) => return None,
        }
        self.sounds.push(sound);
        Some(key)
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
        if let Some(index) = self.sounds.iter().position(|sound| sound.key == key)
            && let Some(playback) = self.sounds.swap_remove(index).playback
        {
            playback.end(&mut self.desk);
        }
    }

    /// Lets a stream fade for this many milliseconds and ends it. Other sounds end at once.
    pub fn fade(&mut self, key: Key, length: u32) {
        let now = self.now;
        match self.get(key) {
            Some(Sound { request, playback: Some(playback), .. }) if request.kind() == Kind::Stream && length > 0 => {
                playback.fade = Some((now, millis(length)));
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

    /// Plays a short sound this many times as fast as it was recorded. Streams keep their speed, as neither game calls
    /// anything of Miles that would change it.
    pub fn set_pitch(&mut self, key: Key, times: f32) {
        let Some(sound) = self.get(key).filter(|sound| sound.kind() != Kind::Stream) else { return };
        (sound.request.pitch, sound.rate) = (Some(Pitch::Fixed(times)), None);
        if let Some(playback) = &sound.playback {
            let rate = (playback.decoder.info().rate as f32 * times) as u32;
            let voice = playback.voice;
            sound.rate = Some(rate);
            self.desk.set_rate(voice, rate);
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

    /// Goes on to the present time: ends what is over, starts what waited, and decodes ahead.
    pub fn update(&mut self, library: &dyn Library) {
        self.now = self.mixed();
        let desk = &self.desk;
        self.sounds.retain(|sound| sound.playback.as_ref().is_none_or(|playback| desk.is_taken(playback.voice)));
        for key in self.sounds.iter().map(|sound| sound.key).collect::<Vec<_>>() {
            self.follow(key);
        }

        let mut waiting: Vec<Sound> = self.sounds.extract_if(.., |sound| sound.playback.is_none()).collect();
        waiting.sort_unstable_by_key(|sound| Reverse(sound.since));
        for mut sound in waiting {
            if self.start(&mut sound, Attempt::Again, library) != Err(Refusal::Lost) {
                self.sounds.push(sound);
            }
        }

        for index in 0..self.sounds.len() {
            self.measure(index);
            let level = self.level(&self.sounds[index]);
            let is_held = self.is_held(&self.sounds[index].request);
            let sound = &mut self.sounds[index];
            let Some(playback) = &mut sound.playback else { continue };
            let voice = playback.voice;
            match playback.motion {
                Motion::Unstarted if !is_held => {
                    self.desk.start(voice, sound.rate.unwrap_or(RATE), level);
                    playback.motion = Motion::Running;
                }
                Motion::Running if is_held => {
                    self.desk.pause(voice);
                    playback.motion = Motion::Paused;
                }
                Motion::Paused if !is_held => {
                    self.desk.resume(voice);
                    playback.motion = Motion::Running;
                }
                _ => {}
            }
            if level != playback.level && playback.motion != Motion::Unstarted {
                self.desk.set_level(voice, level);
            }
            playback.level = level;
            playback.feed(sound.request.life, &mut self.desk);
        }
        self.desk.flush();
    }

    /// Measures again what stands between a sound and the listener. For one that nobody holds this is done only when it
    /// starts (K1 0x005d88f0).
    fn measure(&mut self, index: usize) {
        let sound = &self.sounds[index];
        let Some(playback) = &sound.playback else { return };
        if sound.request.life != Life::Once && self.now - playback.measured >= WALLS_EVERY {
            let hidden = self.hidden(&sound.request);
            if let Some(playback) = &mut self.sounds[index].playback {
                (playback.hidden, playback.measured) = (hidden, self.now);
            }
        }
    }

    /// Ends a sound that got out of reach, has faded or is held by the mode, or lets it wait.
    fn follow(&mut self, key: Key) {
        let Some(sound) = self.sounds.iter().find(|sound| sound.key == key) else { return };
        let Some(playback) = &sound.playback else { return };
        if playback.fade.is_some_and(|(since, length)| self.now - since >= length) {
            self.stop(key);
            return;
        }
        let (is_near, is_held) = (sound.is_near(&self.listener), self.is_held(&sound.request));
        match (sound.kind(), sound.request.life) {
            // One that is held only stands still.
            (Kind::Stream, Life::Repeating) if !is_near => self.rest(key),
            (Kind::Stream, _) => {}
            // The original forgets short sounds when it holds them (K1 0x005d9590).
            (_, Life::Repeating) if is_held || !is_near => self.rest(key),
            (_, Life::Held) if is_held || !is_near => self.stop(key),
            (_, Life::Once) if is_held => self.stop(key),
            (_, Life::Once) if !is_near => {
                if let Some(Sound { playback: Some(playback), .. }) = self.get(key) {
                    playback.counts = false;
                }
            }
            _ => {}
        }
    }

    /// Ends a sound that makes room for another one. One that repeats waits.
    fn give_way(&mut self, key: Key) {
        match self.get(key) {
            Some(sound) if sound.request.life == Life::Repeating => self.rest(key),
            _ => self.stop(key),
        }
    }

    /// Lets a sound that repeats wait. It starts from its beginning later.
    fn rest(&mut self, key: Key) {
        let since = self.next();
        if let Some(sound) = self.sounds.iter_mut().find(|sound| sound.key == key)
            && let Some(playback) = sound.playback.take()
        {
            sound.since = since;
            playback.end(&mut self.desk);
        }
    }

    /// Starts a sound, which is not in the list meanwhile.
    fn start(&mut self, sound: &mut Sound, attempt: Attempt, library: &dyn Library) -> Result<(), Refusal> {
        let Opening { channel, leaving } = match sound.kind() {
            Kind::Stream => self.opening_for_stream(sound, attempt)?,
            _ => self.opening_for_sample(sound, attempt)?,
        };
        // Nobody leaves for a sound that can't be played.
        let ready = match channel {
            Some(channel) => Some((channel, sound.open(library).ok_or(Refusal::Lost)?)),
            None => None,
        };
        for other in leaving.into_iter().flatten() {
            self.give_way(other);
        }
        let (channel, decoder) = ready.ok_or(Refusal::Unheard)?;
        let voice = self.desk.take_voice().ok_or(Refusal::Unheard)?;
        if sound.rate.is_none() {
            sound.rate = Some(self.choose_rate(&sound.request, decoder.info().rate));
        }
        sound.since = self.next();
        let playback = sound.playback.insert(Playback {
            decoder,
            is_complete: false,
            voice,
            channel,
            counts: true,
            motion: Motion::Unstarted,
            fade: None,
            hidden: self.hidden(&sound.request),
            measured: self.now,
            level: Level::SILENT,
        });
        playback.feed(sound.request.life, &mut self.desk);
        Ok(())
    }

    /// How fast a sound plays whose file has this rate.
    fn choose_rate(&mut self, request: &Request, rate: u32) -> u32 {
        match request.pitch.unwrap_or(Pitch::Random(self.groups.get(request.group).variance)) {
            _ if request.kind() == Kind::Stream => rate,
            Pitch::Fixed(times) => (rate as f32 * times) as u32,
            // K1 0x005db3d0
            Pitch::Random(variance) => {
                let most = rate as f32 * variance;
                match self.random.next() % 2 {
                    0 => rate - self.random.below((most * 0.5) as u32),
                    _ => rate + self.random.below(most as u32),
                }
            }
        }
    }

    /// K1 0x005db4d0.
    fn opening_for_sample(&self, sound: &Sound, attempt: Attempt) -> Result<Opening, Refusal> {
        if self.is_held(&sound.request) || !sound.is_near(&self.listener) {
            return Err(Refusal::Unheard);
        }
        let group = self.groups.get(sound.request.group);
        let samples = || self.playing().filter(|(sound, _)| sound.kind() != Kind::Stream);
        let mut first = None;
        if self.is_full(sound.request.group) {
            if attempt == Attempt::Again || !group.gives_way {
                return Err(Refusal::Unheard);
            }
            // The newest one of the group makes room, but only if it belongs to somebody. One that nobody holds plays on
            // beside the new one, however many there are (K1 0x005d7fe0).
            let same =
                samples().filter(|(other, playback)| other.request.group == sound.request.group && playback.counts);
            let newest = same.max_by_key(|(other, _)| other.since);
            first = newest.filter(|(other, _)| other.request.life != Life::Once).map(|(other, _)| other.key);
        }
        let count = if sound.kind() == Kind::Placed { self.rules.placed } else { self.rules.flat };
        let others = || samples().filter(|(other, _)| other.kind() == sound.kind() && Some(other.key) != first);
        if let Some(channel) = (0..count).find(|channel| others().all(|(_, playback)| playback.channel != *channel)) {
            return Ok(Opening { channel: Some(channel), leaving: [first, None] });
        }
        // The least important one gives way, if it is less important than this one (K1 0x005d8eb0, 0x005d8ff0).
        let least = others().max_by_key(|(other, playback)| (self.priority(other), Reverse(playback.channel)));
        let least = least.filter(|(least, _)| self.priority(least) > group.priority);
        let (least, channel) = least.map(|(least, playback)| (least.key, playback.channel)).unzip();
        Ok(Opening { channel, leaving: [first, least] })
    }

    /// K1 0x005dca30, K2 0x0070c0c0.
    fn opening_for_stream(&self, sound: &Sound, attempt: Attempt) -> Result<Opening, Refusal> {
        let group = self.groups.get(sound.request.group);
        let repeats = |sound: &Sound| sound.request.life == Life::Repeating;
        let streams = || self.playing().map(|(sound, _)| sound).filter(|sound| sound.kind() == Kind::Stream);
        let mut first = None;
        if self.is_full(sound.request.group) {
            if attempt == Attempt::Again || !group.gives_way {
                return Err(Refusal::Unheard);
            }
            let same = streams().filter(|other| other.request.group == sound.request.group);
            first = same.max_by_key(|other| other.since).map(|other| other.key);
        }
        // One that plays once starts even when nobody is near. For one that repeats, the other has left in vain then.
        if repeats(sound) && !sound.is_near(&self.listener) {
            return Ok(Opening { channel: None, leaving: [first, None] });
        }
        if first.is_some() || streams().count() < self.rules.streams {
            return Ok(Opening { channel: Some(0), leaving: [first, None] });
        }
        // Only a stream that repeats gives way to one of another group (K1 0x005d8470).
        let least = streams().filter(|other| repeats(other)).max_by_key(|other| (self.priority(other), other.since));
        match least.filter(|least| self.priority(least) > group.priority) {
            _ if attempt == Attempt::Again => Err(Refusal::Unheard),
            Some(least) => Ok(Opening { channel: Some(0), leaving: [Some(least.key), None] }),
            None => Err(Refusal::Lost),
        }
    }

    /// The next number of the counter that orders all sounds.
    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    fn get(&mut self, key: Key) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|sound| sound.key == key)
    }

    fn playing(&self) -> impl Iterator<Item = (&Sound, &Playback)> {
        self.sounds.iter().filter_map(|sound| Some((sound, sound.playback.as_ref()?)))
    }

    fn priority(&self, sound: &Sound) -> u8 {
        self.groups.get(sound.request.group).priority
    }

    fn is_full(&self, group: SoundGroup) -> bool {
        let count = self.playing().filter(|(sound, playback)| sound.request.group == group && playback.counts).count();
        count >= self.groups.get(group).most.into()
    }

    fn is_held(&self, request: &Request) -> bool {
        // The music of K1's dark ending goes on through the movie after it (K1 0x005dc3c0).
        is_held(self.mode, request.group) && request.file.name.as_str() != "evil_ending"
    }

    fn hidden(&self, request: &Request) -> f32 {
        match (&self.walls, request.place) {
            (Some(walls), Some(place)) => kept_away(&**walls, place, self.listener.place),
            _ => 0.0,
        }
    }

    /// How loud a sound is now (K1 0x005db800 and 0x005dc930, K2 0x0070fdc0 and 0x0070dfe0).
    fn level(&self, sound: &Sound) -> Level {
        let Some(playback) = &sound.playback else { return Level::SILENT };
        let Request { group, volume, .. } = sound.request;
        let kind = sound.kind();
        let volume = match playback.fade {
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
            (Kind::Placed, Some(place)) => (self.rules.place)(&self.listener, place, sound.reach, playback.hidden),
            (Kind::Stream, Some(place)) => place::stream(&self.listener, place, sound.reach, playback.hidden),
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
                self.playing.update(&self.library);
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
    fn a_group_gives_way_even_if_the_new_sound_finds_no_place() {
        let mut test = Test::new(Game::K1, &[(SoundGroup::Interface, [11, 127, 1, 1, 10, 20])]);
        let placed = test.play(at(sound("half", SoundGroup::Interface, Life::Held), 1.0, 0.0)).expect("it plays");
        assert_eq!(test.play(sound("missing", SoundGroup::Interface, Life::Held)), None);
        assert!(test.playing.has(placed), "nobody leaves for a sound that doesn't exist");
        // Everything else without a position is more important, and what the first one leaves is of no use to the new one.
        let important = Request { volume: 0, ..sound("half", SoundGroup::Scripted, Life::Once) };
        let others: Vec<Key> = (0..12).map(|_| test.play(important).expect("it plays")).collect();
        assert_eq!(test.play(sound("half", SoundGroup::Interface, Life::Held)), None);
        assert!(!test.playing.has(placed));
        assert!(others.iter().all(|key| test.playing.has(*key)));
    }

    #[test]
    fn a_file_is_read_only_when_somebody_hears_it() {
        let mut test = Test::new(Game::K1, &[]);
        let far = at(stream("quarter", SoundGroup::PlacedLoop, Life::Repeating), 100.0, 0.0);
        let key = test.play(far).expect("it waits");
        let gone =
            test.play(at(stream("missing", SoundGroup::PlacedLoop, Life::Repeating), 100.0, 0.0)).expect("it waits");
        test.run(50);
        assert!(test.playing.playing().next().is_none() && test.playing.has(gone));
        test.walk_to(99.0, 0.0);
        test.run(50);
        assert!(test.playing.has(key) && !test.playing.has(gone), "only now it is known that there is no such file");
        assert_eq!(test.playing.playing().count(), 1);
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
    fn a_full_group_of_streams_gives_way_even_if_nobody_hears_the_new_one() {
        let mut test = Test::new(Game::K1, &[(SoundGroup::PlacedLoop, [5, 127, 1, 1, 3, 30])]);
        let loop_at = |x| at(stream("steps", SoundGroup::PlacedLoop, Life::Repeating), x, 0.0);
        test.play(loop_at(25.0)).expect("it plays");
        let grown = test.run(500)[23_000][1];
        test.play(loop_at(75.0)).expect("it waits");
        let after = test.run(20)[900][1];
        assert!(after > 0.0 && after < grown / 10.0, "the first one had to leave and starts over: {grown} to {after}");
        // Now the first one leaves again. When all three are in reach, the last one is the newest that waits.
        let last = test.play(loop_at(80.0)).expect("it waits");
        test.walk_to(52.0, 0.0);
        test.run(10);
        let keys: Vec<Key> = test.playing.playing().map(|(sound, _)| sound.key).collect();
        assert_eq!(keys, [last]);
        assert_eq!(test.playing.sounds.len(), 3);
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
            rates.extend(test.playing.sounds.iter().filter_map(|sound| sound.rate));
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
    fn streams_keep_their_speed() {
        let mut test = Test::new(Game::K2, &[]);
        let fast = Request { pitch: Some(Pitch::Fixed(2.0)), ..stream("steps", SoundGroup::Speech, Life::Once) };
        let key = test.play(fast).expect("it plays");
        test.run(100);
        test.playing.set_pitch(key, 2.0);
        let out = test.run(100);
        assert!((out[4000][0] - 8800.0 / 48_000.0 / 2.0).abs() < 1e-3);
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
            test.playing.playing().map(|(_, playback)| playback.level.room).collect::<Vec<_>>()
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
        let hidden = |test: &mut Test| test.playing.playing().map(|(_, playback)| playback.hidden).collect::<Vec<_>>();
        test.run(100);
        assert_eq!(hidden(&mut test), [0.4, 0.4]);
        test.run(100);
        assert_eq!(hidden(&mut test), [0.4, 0.0]);
    }
}
