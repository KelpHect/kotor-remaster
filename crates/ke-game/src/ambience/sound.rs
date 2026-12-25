use std::sync::Arc;

use ke_formats::ResRef;
use ke_formats::area::AreaProperties;
use ke_formats::objects::Uts;
use ke_frame::{
    AmbienceChange, AreaAmbience, AreaMusic, AreaSound, MusicChange, ObjectId, Reach, RoomSound, SoundEvent,
    SoundObject, SoundObjectChange, SoundTimes, TimeOfDay,
};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::area::Area;
use crate::content::Content;
use crate::module::Stage;
use crate::object::{Object, ObjectType};
use crate::script::{Ctx, Table};
use crate::world::World;

/// What only sounds have. When they are heard is up to the audio.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Emitter {
    /// Whether it plays.
    pub active: bool,
    /// How loud it is, from 0 to 127.
    pub volume: u8,
    /// By how much of its pitch each playing may differ.
    pub pitch_variation: f32,
    /// Its speed and pitch, where 1 is as recorded.
    pub fixed_variance: f32,
    /// What stays the same for ever.
    pub score: Arc<Score>,
}

/// What a sound plays, and how.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Score {
    /// The files, in the order they play.
    pub files: Vec<ResRef>,
    /// Whether it is heard from its place, or else the same everywhere.
    pub is_positional: bool,
    /// Whether its first file repeats without end.
    pub is_looping: bool,
    /// Whether the files start again after the last one.
    pub is_continuous: bool,
    /// Whether they are shuffled each time.
    pub is_random: bool,
    /// Whether it was meant to be heard from different places.
    pub is_random_place: bool,
    /// By how much each playing may be louder or softer.
    pub volume_variation: u8,
    /// How long it is quiet between two files, in milliseconds.
    pub interval: u32,
    /// By how much each pause may be longer or shorter.
    pub interval_variation: u32,
    /// Up to how many metres it is as loud as it gets, and from where on it isn't heard.
    pub reach: [f32; 2],
    /// When it plays: 0 in `hours`, 1 by day, 2 by night, 3 always.
    pub times: u8,
    /// One bit for each hour.
    pub hours: u32,
}

impl Emitter {
    /// What a template says (K1 0x005c9040).
    pub(crate) fn read(from: &Uts) -> Self {
        let score = Score {
            files: from.sounds.clone(),
            is_positional: from.is_positional,
            is_looping: from.is_looping,
            is_continuous: from.is_continuous,
            is_random: from.is_random,
            is_random_place: from.random_position,
            volume_variation: from.volume_variation,
            interval: from.interval,
            interval_variation: from.interval_variation,
            reach: [from.min_distance, from.max_distance],
            times: from.times,
            hours: from.hours,
        };
        Self {
            active: from.is_active,
            volume: from.volume,
            pitch_variation: from.pitch_variation,
            fixed_variance: from.fixed_variance,
            score: Arc::new(score),
        }
    }

    fn heard(&self, id: ObjectId, place: Vec3) -> SoundObject {
        let score = &*self.score;
        let [near, far] = score.reach;
        SoundObject {
            id,
            sounds: score.files.clone(),
            place,
            active: self.active,
            positional: score.is_positional,
            looping: score.is_looping,
            continuous: score.is_continuous,
            random: score.is_random,
            random_place: score.is_random_place,
            volume: self.volume,
            volume_variation: score.volume_variation,
            interval_ms: score.interval,
            interval_variation_ms: score.interval_variation,
            pitch_variation: self.pitch_variation,
            fixed_variance: self.fixed_variance,
            reach: Reach { near, far },
            times: match score.times {
                0 => SoundTimes::Hours(score.hours),
                1 => SoundTimes::Day,
                2 => SoundTimes::Night,
                _ => SoundTimes::Always,
            },
        }
    }
}

/// The music and the background sound that an area begins with (K1 0x005c95f0).
pub(crate) fn tracks(from: &AreaProperties) -> (AreaMusic, AreaAmbience) {
    let music = AreaMusic {
        day: from.music_day as u32,
        night: from.music_night as u32,
        battle: from.music_battle as u32,
        delay_ms: from.music_delay as u32,
        playing: true,
        fighting: false,
    };
    let background = AreaAmbience {
        day: from.ambient_day as u32,
        night: from.ambient_night as u32,
        day_volume: from.ambient_day_volume as u8,
        night_volume: from.ambient_night_volume as u8,
        playing: true,
    };
    (music, background)
}

/// An area that the party comes back to remembers its tracks, but not whether a script had stopped them, and no fight.
pub(crate) fn forget_plays(area: &mut Area) {
    (area.music.playing, area.music.fighting, area.background.playing) = (true, false, true);
}

/// Everything that is to be heard in the area. Whoever goes on with a world from the middle, such as a saved one, sends it
/// as [`SoundEvent::EnterArea`].
pub fn heard(world: &World) -> AreaSound {
    let sounds = world.objects.of_type(ObjectType::Sound);
    AreaSound {
        music: world.area.music,
        ambience: world.area.background,
        objects: sounds.filter_map(|object| Some(object.sound()?.heard(object.id(), object.position()))).collect(),
        time: time(world),
    }
}

/// The time of day for the audio.
pub(super) fn time(world: &World) -> TimeOfDay {
    let daytime = world.module.daytime;
    TimeOfDay { night: daytime.phase.is_dark(), hour: daytime.hour }
}

/// What the room of the leader does to the sound.
pub(crate) fn room_sound(world: &World, content: &Content) -> Option<RoomSound> {
    let room = super::room(world, content)?;
    Some(RoomSound { environment: u8::try_from(room.reverb).unwrap_or_default(), ambience: room.ambient_scale })
}

/// A fight begins or ends for the player's ears (K1 0x005c9b90).
pub fn fight(ctx: &mut Ctx<'_>, fighting: bool) {
    let area = ctx.world.area.object;
    change_music(ctx, area, |music| replace(&mut music.fighting, fighting).then_some(MusicChange::Fight(fighting)));
}

/// Puts in a new value and says whether it differs from the old one.
fn replace<T: PartialEq>(old: &mut T, new: T) -> bool {
    let is_new = *old != new;
    *old = new;
    is_new
}

/// Changes the music of an area. Scripts name the area, but there is only one.
fn change_music(ctx: &mut Ctx<'_>, area: ObjectId, change: impl FnOnce(&mut AreaMusic) -> Option<MusicChange>) {
    if area == ctx.world.area.object
        && let Some(change) = change(&mut ctx.world.area.music)
    {
        tell(ctx, SoundEvent::Music(change));
    }
}

fn change_background(
    ctx: &mut Ctx<'_>,
    area: ObjectId,
    change: impl FnOnce(&mut AreaAmbience) -> Option<AmbienceChange>,
) {
    if area == ctx.world.area.object
        && let Some(change) = change(&mut ctx.world.area.background)
    {
        tell(ctx, SoundEvent::Ambience(change));
    }
}

fn change_sound(ctx: &mut Ctx<'_>, id: ObjectId, change: impl FnOnce(&mut Emitter) -> Option<SoundObjectChange>) {
    let sound = ctx.world.objects.get_mut(id).and_then(Object::sound_mut);
    if let Some(change) = sound.and_then(change) {
        tell(ctx, SoundEvent::Object(id, change));
    }
}

/// Before the party has arrived nobody hears anything. What scripts change then is in [`heard`].
fn tell(ctx: &mut Ctx<'_>, event: SoundEvent) {
    if ctx.world.module.stage != Stage::Opening {
        ctx.output.sounds.push(event);
    }
}

pub(crate) fn register(table: &mut Table) {
    register_music(table);
    register_background(table);
    register_sounds(table);
}

/// K1 0x005c9900 to 0x005c9c30. Whether a value is new decides if the audio hears of it, except for the track by day.
fn register_music(table: &mut Table) {
    let play = |playing: bool| {
        move |ctx: &mut Ctx<'_>, area: ObjectId| {
            change_music(ctx, area, |music| {
                music.playing = playing;
                Some(MusicChange::Play(playing))
            });
        }
    };
    table.add(Action::MusicBackgroundPlay, play(true));
    table.add(Action::MusicBackgroundStop, play(false));
    table.add(Action::MusicBackgroundSetDelay, |ctx: &mut Ctx<'_>, area: ObjectId, millis: i32| {
        let millis = millis as u32;
        change_music(ctx, area, |music| replace(&mut music.delay_ms, millis).then_some(MusicChange::Delay(millis)));
    });
    // The last argument is new in K2. It only sets a flag of the stream (K2 0x0070b470).
    table.add(Action::MusicBackgroundChangeDay, |ctx: &mut Ctx<'_>, area: ObjectId, track: i32, _: Option<i32>| {
        change_music(ctx, area, |music| {
            music.day = track as u32;
            Some(MusicChange::Day(music.day))
        });
    });
    table.add(Action::MusicBackgroundChangeNight, |ctx: &mut Ctx<'_>, area: ObjectId, track: i32, _: Option<i32>| {
        let track = track as u32;
        change_music(ctx, area, |music| replace(&mut music.night, track).then_some(MusicChange::Night(track)));
    });
    let fight_in = |fighting: bool| {
        move |ctx: &mut Ctx<'_>, area: ObjectId| {
            if area == ctx.world.area.object {
                fight(ctx, fighting);
            }
        }
    };
    table.add(Action::MusicBattlePlay, fight_in(true));
    table.add(Action::MusicBattleStop, fight_in(false));
    table.add(Action::MusicBattleChange, |ctx: &mut Ctx<'_>, area: ObjectId, track: i32| {
        let track = track as u32;
        change_music(ctx, area, |music| replace(&mut music.battle, track).then_some(MusicChange::Battle(track)));
    });
    let track = |get: fn(&AreaMusic) -> u32| {
        move |ctx: &mut Ctx<'_>, area: ObjectId| {
            if area == ctx.world.area.object { get(&ctx.world.area.music) as i32 } else { 0 }
        }
    };
    table.add(Action::MusicBackgroundGetDayTrack, track(|music| music.day));
    table.add(Action::MusicBackgroundGetNightTrack, track(|music| music.night));
    table.add(Action::MusicBackgroundGetBattleTrack, track(|music| music.battle));
    // It takes the place of the player's setting until that is changed again, and no game remembers it (K1 0x00547ef0).
    table.add(Action::SetMusicVolume, |ctx: &mut Ctx<'_>, volume: f32| {
        ctx.output.sounds.push(SoundEvent::Music(MusicChange::Volume(volume.clamp(0.0, 1.0))));
    });
    // It writes into the file with the settings that the main menu may play all music (K2 0x0069ba00). This program has no
    // such choice there.
    table.k2(Action::UnlockAllSongs, |_: &mut Ctx<'_>| {});
}

/// K1 0x005c9cd0 to 0x005c9f80.
fn register_background(table: &mut Table) {
    let play = |playing: bool| {
        move |ctx: &mut Ctx<'_>, area: ObjectId| {
            change_background(ctx, area, |background| {
                background.playing = playing;
                Some(AmbienceChange::Play(playing))
            });
        }
    };
    table.add(Action::AmbientSoundPlay, play(true));
    table.add(Action::AmbientSoundStop, play(false));
    table.add(Action::AmbientSoundChangeDay, |ctx: &mut Ctx<'_>, area: ObjectId, track: i32| {
        let track = track as u32;
        change_background(ctx, area, |sound| replace(&mut sound.day, track).then_some(AmbienceChange::Day(track)));
    });
    table.add(Action::AmbientSoundChangeNight, |ctx: &mut Ctx<'_>, area: ObjectId, track: i32| {
        let track = track as u32;
        change_background(ctx, area, |sound| replace(&mut sound.night, track).then_some(AmbienceChange::Night(track)));
    });
    // Although the full level is 127, only numbers up to 100 count.
    let level = |volume: i32| u8::try_from(volume).ok().filter(|volume| *volume <= 100);
    table.add(Action::AmbientSoundSetDayVolume, move |ctx: &mut Ctx<'_>, area: ObjectId, volume: i32| {
        let Some(volume) = level(volume) else { return };
        change_background(ctx, area, |sound| {
            replace(&mut sound.day_volume, volume).then_some(AmbienceChange::DayVolume(volume))
        });
    });
    table.add(Action::AmbientSoundSetNightVolume, move |ctx: &mut Ctx<'_>, area: ObjectId, volume: i32| {
        let Some(volume) = level(volume) else { return };
        change_background(ctx, area, |sound| {
            replace(&mut sound.night_volume, volume).then_some(AmbienceChange::NightVolume(volume))
        });
    });
}

/// K1 0x005c8bd0 to 0x005c8e50.
fn register_sounds(table: &mut Table) {
    let play = |active: bool| {
        move |ctx: &mut Ctx<'_>, id: ObjectId| {
            change_sound(ctx, id, |sound| {
                sound.active = active;
                Some(if active { SoundObjectChange::Play } else { SoundObjectChange::Stop })
            });
        }
    };
    table.add(Action::SoundObjectPlay, play(true));
    table.add(Action::SoundObjectStop, play(false));
    let stop = play(false);
    table.add(Action::SoundObjectFadeAndStop, move |ctx: &mut Ctx<'_>, id: ObjectId, _: f32| stop(ctx, id));
    table.add(Action::SoundObjectSetVolume, |ctx: &mut Ctx<'_>, id: ObjectId, volume: i32| {
        let volume = volume.clamp(0, 127) as u8;
        change_sound(ctx, id, |sound| replace(&mut sound.volume, volume).then_some(SoundObjectChange::Volume(volume)));
    });
    // Of anything else it gives back the number (K1 0x00543b80).
    table.add(Action::SoundObjectGetVolume, |ctx: &mut Ctx<'_>, id: ObjectId| {
        sound(ctx, id).map_or(id.raw() as i32, |sound| sound.volume.into())
    });
    table.add(Action::SoundObjectSetPosition, |ctx: &mut Ctx<'_>, id: ObjectId, place: Vec3| {
        let Some(object) = ctx.world.objects.get(id).filter(|object| object.sound().is_some()) else { return };
        if object.position() != place {
            ctx.world.objects.set_position(id, place);
            tell(ctx, SoundEvent::Object(id, SoundObjectChange::Place(place)));
        }
    });
    table.add(Action::SoundObjectSetPitchVariance, |ctx: &mut Ctx<'_>, id: ObjectId, by: f32| {
        change_sound(ctx, id, |sound| {
            replace(&mut sound.pitch_variation, by).then_some(SoundObjectChange::PitchVariation(by))
        });
    });
    table.add(Action::SoundObjectSetFixedVariance, |ctx: &mut Ctx<'_>, id: ObjectId, factor: f32| {
        change_sound(ctx, id, |sound| {
            replace(&mut sound.fixed_variance, factor).then_some(SoundObjectChange::FixedVariance(factor))
        });
    });
    table.add(Action::SoundObjectGetPitchVariance, |ctx: &mut Ctx<'_>, id: ObjectId| {
        sound(ctx, id).map_or(0.0, |sound| sound.pitch_variation)
    });
    table.add(Action::SoundObjectGetFixedVariance, |ctx: &mut Ctx<'_>, id: ObjectId| {
        sound(ctx, id).map_or(0.0, |sound| sound.fixed_variance)
    });
}

fn sound<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Emitter> {
    ctx.world.objects.get(id)?.sound()
}
