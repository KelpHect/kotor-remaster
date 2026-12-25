use ke_formats::ResRef;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::ObjectId;

/// What the game, the interface and movies ask of the sound.
///
/// Nothing comes back. How long a sound lasts is known from its file, so that the game does the same on a machine without
/// a sound device.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundEvent {
    /// Plays a sound once.
    Play(Sound),
    /// Starts a sound that repeats until it is stopped. It takes the place of the one with the same id.
    Start(SoundId, Sound),
    /// Changes a sound that was started, if it still plays.
    Change(SoundId, SoundChange),
    /// Ends a sound that was started.
    Stop(SoundId),
    /// A foot touches the ground.
    Footstep(Footstep),
    /// A creature calls out. It has one voice, so this cuts off what it called before.
    Voice(Voice),
    /// A recorded line of a conversation, which cuts off the one before. `None` ends it.
    Line(Option<ResRef>),
    /// A recorded line that is heard where its speaker stands, with a text above the head. `None` ends it.
    Bark(ObjectId, Option<Bark>),
    /// A sound of the interface: a row of `guisounds.2da`.
    Interface(u8),
    /// An area is entered or a save is loaded. Everything of the area before ends.
    EnterArea(Box<AreaSound>),
    /// The area is left, and all its sounds end.
    LeaveArea,
    /// Changes the music.
    Music(MusicChange),
    /// Changes the background sound of the area.
    Ambience(AmbienceChange),
    /// Changes a sound object of the area.
    Object(ObjectId, SoundObjectChange),
    /// The time of day in the area.
    TimeOfDay(TimeOfDay),
    /// The room the player's character stands in.
    Room(RoomSound),
    /// A conversation begins or ends.
    Conversation(bool),
    /// What may be heard at the moment.
    Mode(SoundMode),
}

/// What a sound is for: a row of `prioritygroups.2da`.
///
/// It decides how loud the sound is, which volume setting it follows, how many of the kind play at once and which one
/// gives way when there are too many.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SoundGroup {
    /// A body that hits the ground. Nothing pushes it aside.
    Unmaskable = 0,
    /// The flourish that ends battle music.
    Stinger = 1,
    /// Music of areas, battles, menus and loading screens.
    Music = 2,
    /// A streamed sound that plays once.
    Streamed = 3,
    /// Background sound of an area, and music of a conversation.
    AreaLoop = 4,
    /// A repeating sound object with a place.
    PlacedLoop = 5,
    /// A repeating sound of the character the player controls, such as the hum of a lightsaber.
    PlayerLoop = 6,
    /// A repeating sound of any other creature.
    CreatureLoop = 7,
    /// The voice of the character the player controls.
    PlayerVoice = 8,
    /// Lines of conversations, and voices of companions.
    Speech = 9,
    /// Played by a script.
    Scripted = 10,
    /// The interface.
    Interface = 11,
    /// Spells that fill an area.
    AreaSpell = 12,
    /// Other spells and visual effects.
    Spell = 13,
    /// Something that flies.
    Projectile = 14,
    /// Swings and hits.
    Combat = 15,
    /// The voice of a large creature.
    LargeVoice = 16,
    /// The voice of any other creature.
    CreatureVoice = 17,
    /// Footsteps of a large creature.
    LargeStep = 18,
    /// Footsteps of the character the player controls.
    PlayerStep = 19,
    /// Footsteps of any other creature.
    CreatureStep = 20,
    /// A sound object that is heard everywhere and plays once.
    Once = 21,
    /// A sound object, door or placeable with a place that plays once.
    PlacedOnce = 22,
    /// Anything without a kind of its own.
    Default = 23,
    /// An enemy in a minigame.
    MinigameEnemy = 24,
    /// Built into the model of a room.
    Room = 25,
    /// A line with a text above the speaker's head.
    Bark = 26,
}

/// A sound to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// The file.
    pub name: ResRef,
    /// What it is for.
    pub group: SoundGroup,
    /// Where it is heard. `None` is the same in both ears wherever the listener is.
    pub place: Option<Vec3>,
    /// From 0 to 127, the full level of its group.
    pub volume: u8,
    /// How loud it stays with distance. `None` takes the distances of its group.
    pub reach: Option<Reach>,
    /// By how much of its pitch each playing may differ. `None` takes the value of its group.
    pub variance: Option<f32>,
}

/// How a placed sound fades with distance, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Up to here it has its full level.
    pub near: f32,
    /// From here on it isn't heard.
    pub far: f32,
}

/// Names a sound that was started: who makes it, and which of the maker's sounds it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SoundId {
    /// Who makes the sound.
    pub owner: ObjectId,
    /// Which of the owner's sounds.
    pub slot: u32,
}

/// A change to a sound that plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundChange {
    /// It is somewhere else now.
    Place(Vec3),
    /// From 0 to 127.
    Volume(u8),
    /// Its speed and pitch, where 1 is as recorded. Only values from 0.5 to 2 count.
    Rate(f32),
}

/// A foot that touches the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footstep {
    /// Where.
    pub place: Vec3,
    /// The kind of feet: a row of `footstepsounds.2da`, from the creature's appearance.
    pub feet: u16,
    /// What it steps on: a row of `surfacemat.2da`.
    pub surface: u16,
    /// Whose foot it is.
    pub maker: Maker,
    /// Whether the creature sneaks.
    pub stealthy: bool,
}

/// A creature that calls out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    /// The creature.
    pub speaker: ObjectId,
    /// Where it stands.
    pub place: Vec3,
    /// Its sound set: a row of `soundset.2da`.
    pub set: u16,
    /// What it calls: an entry of the sound set, from 0.
    pub entry: u8,
    /// What it is to the player.
    pub maker: Maker,
}

/// A line that is heard where its speaker stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bark {
    /// The file.
    pub name: ResRef,
    /// Where the speaker stands.
    pub place: Vec3,
}

/// A creature that makes a sound, as far as the sound needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Maker {
    /// What it is to the player.
    pub role: Role,
    /// Its size category in `creaturesize.2da`: 1 to 3 are small and medium.
    pub size: u8,
}

/// What a creature is to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The character the player controls.
    Controlled,
    /// Another member of the party.
    Companion,
    /// Anyone else.
    Other,
}

/// The sounds of an area as they stand when it is entered.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaSound {
    /// Its music.
    pub music: AreaMusic,
    /// Its background sound.
    pub ambience: AreaAmbience,
    /// Its sound objects, in the order of the file.
    pub objects: Vec<SoundObject>,
    /// The time of day in it.
    pub time: TimeOfDay,
}

/// The music of an area. Tracks are rows of `ambientmusic.2da`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct AreaMusic {
    /// The track by day.
    pub day: u32,
    /// The track by night.
    pub night: u32,
    /// The track in a fight.
    pub battle: u32,
    /// How long it is quiet between two playings of the track, in milliseconds.
    pub delay_ms: u32,
    /// Whether the track plays at all.
    pub playing: bool,
    /// Whether a fight goes on.
    pub fighting: bool,
}

/// The background sound of an area. Tracks are rows of `ambientsound.2da`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct AreaAmbience {
    /// The sound by day.
    pub day: u32,
    /// The sound by night.
    pub night: u32,
    /// How loud it is by day, from 0 to 127.
    pub day_volume: u8,
    /// How loud it is by night, from 0 to 127.
    pub night_volume: u8,
    /// Whether it plays at all.
    pub playing: bool,
}

/// A sound object of an area: one or more sounds that play one after the other.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundObject {
    /// Its number in the game world.
    pub id: ObjectId,
    /// The files, in the order they play.
    pub sounds: Vec<ResRef>,
    /// Where it is.
    pub place: Vec3,
    /// Whether it plays.
    pub active: bool,
    /// Whether it is heard from its place, or else the same everywhere.
    pub positional: bool,
    /// Whether its first sound repeats without end.
    pub looping: bool,
    /// Whether the list starts again after its last sound.
    pub continuous: bool,
    /// Whether the list is shuffled each time it starts again.
    pub random: bool,
    /// Whether its author wanted it to play around its place. The original never moves it, but it doesn't join the end of
    /// such a sound to its beginning either.
    pub random_place: bool,
    /// How loud it is, from 0 to 127.
    pub volume: u8,
    /// By how much each playing may be louder or softer.
    pub volume_variation: u8,
    /// How long it is quiet between two sounds, in milliseconds.
    pub interval_ms: u32,
    /// By how much each pause may be longer or shorter, in milliseconds.
    pub interval_variation_ms: u32,
    /// By how much of its pitch each playing may differ. It has no effect while `fixed_variance` is from 0.5 to 2, and that is
    /// 1 unless a script changes it (K1 0x005c8f30, 0x005db980).
    pub pitch_variation: f32,
    /// Its speed and pitch, where 1 is as recorded.
    pub fixed_variance: f32,
    /// How it fades with distance.
    pub reach: Reach,
    /// When it is heard.
    pub times: SoundTimes,
}

/// When a sound object is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundTimes {
    /// Day and night.
    Always,
    /// Only by day.
    Day,
    /// Only by night.
    Night,
    /// In the hours whose bit is set. Bit 0 is the hour after midnight.
    Hours(u32),
}

/// A change to a sound object, by a script.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundObjectChange {
    /// Starts it, unless a sound of it is heard already.
    Play,
    /// Ends it at once. The original does the same for `SoundObjectFadeAndStop`: it begins to fade the sound and ends it one
    /// frame later (K1 0x0066bbd0, K2 0x00801090).
    Stop,
    /// How loud it is, from 0 to 127.
    Volume(u8),
    /// It is somewhere else now.
    Place(Vec3),
    /// By how much of its pitch each playing may differ.
    PitchVariation(f32),
    /// Its speed and pitch, where 1 is as recorded.
    FixedVariance(f32),
}

/// A change to the music.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicChange {
    /// Plays the track of the area, or ends it.
    Play(bool),
    /// A fight begins or ends.
    Fight(bool),
    /// The area's track by day.
    Day(u32),
    /// The area's track by night.
    Night(u32),
    /// The area's track in a fight.
    Battle(u32),
    /// How long it is quiet between two playings of the area's track, in milliseconds.
    Delay(u32),
    /// Sets the volume from a script, in place of the player's setting.
    Volume(f32),
    /// Music that belongs to a conversation. `None` ends it.
    Conversation(Option<ResRef>),
    /// Music of the main menu. `None` ends it.
    Menu(Option<ResRef>),
    /// Music of a loading screen. `None` ends it.
    Loading(Option<ResRef>),
}

/// A change to the background sound of an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbienceChange {
    /// Plays it, or ends it.
    Play(bool),
    /// The sound by day.
    Day(u32),
    /// The sound by night.
    Night(u32),
    /// How loud it is by day, from 0 to 127.
    DayVolume(u8),
    /// How loud it is by night, from 0 to 127.
    NightVolume(u8),
}

/// The time of day, as far as the sound needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeOfDay {
    /// Night begins with dusk and ends with dawn.
    pub night: bool,
    /// The hour, from 0 to 23.
    pub hour: u8,
}

/// How a room changes what is heard in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomSound {
    /// How it echoes: a row of `soundeax.2da`.
    pub environment: u8,
    /// How loud the background sound of the area is in it.
    pub ambience: f32,
}

/// What may be heard at the moment. The rest stands still and goes on from the same place later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SoundMode {
    /// Everything.
    #[default]
    Playing,
    /// The game is paused: music, background sound and interface.
    Paused,
    /// A screen of the interface covers the game: music and interface.
    Screen,
    /// A movie plays: nothing else.
    Movie,
    /// Everything has faded to silence.
    Muted,
    /// The program is in the background: nothing.
    Away,
}

/// Where the player hears from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    /// The place of the head.
    pub place: Vec3,
    /// Where it looks.
    pub forward: Vec3,
    /// Where the top of the head points.
    pub up: Vec3,
}
