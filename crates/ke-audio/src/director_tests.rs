//! The whole way from the events of the game to what is heard, with sounds and tables made up here.

use ke_formats::{Game, ResRef};
use ke_frame::{
    AmbienceChange, AreaAmbience, AreaMusic, AreaSound, Bark, Footstep, Maker, MusicChange, ObjectId, Reach, Role,
    RoomSound, Sound, SoundChange, SoundEvent, SoundGroup, SoundId, SoundMode, SoundObject, SoundObjectChange,
    SoundSettings, SoundTimes, TimeOfDay, Voice,
};
use ke_math::Vec3;

use crate::audio::{Setting, Studio};
use crate::groups::tests::groups;
use crate::mixer::RATE;
use crate::playing::tests::MadeUp;
use crate::tables::{Feet, Tables, Track};

fn name(text: &str) -> ResRef {
    ResRef::new(text).expect("a short name")
}

/// Every sound has a steady level of its own, so that a sum tells which of them are heard.
const SOUNDS: [(&str, f32, u32); 12] = [
    ("day", 0.5, 2000),
    ("night", 0.25, 2000),
    ("battle", 0.125, 1000),
    ("sting", 0.0625, 500),
    ("wind", 0.031_25, 700),
    ("crickets", 0.015_625, 700),
    ("line", 0.5, 1000),
    ("n_growl", 0.5, 1000),
    ("click", 0.5, 300),
    ("first", 0.5, 100),
    ("second", 0.25, 200),
    ("third", 0.125, 100),
];

pub(crate) fn tables(game: Game) -> Tables {
    let track = |file: &str, stingers: &[&str]| Track {
        file: Some(name(file)),
        stingers: stingers.iter().map(|text| name(text)).collect(),
    };
    Tables {
        game,
        groups: groups(&[]),
        music: vec![Track::default(), track("battle", &["sting"]), track("day", &[]), track("night", &[])],
        backgrounds: vec![None, Some(name("wind")), Some(name("crickets"))],
        interface: vec![Some(name("click")), None],
        feet: vec![
            Feet { variance: None, rolls: false, steps: vec![[None; 3], [Some(name("first")); 3]] },
            Feet { variance: Some(0.0), rolls: false, steps: vec![[None; 3], [Some(name("second")); 3]] },
            Feet { variance: None, rolls: true, steps: vec![[None; 3], [Some(name("third")); 3]] },
        ],
        calls: vec![vec![None, Some(name("n_growl"))]],
    }
}

pub(crate) fn library() -> MadeUp {
    let mut library = MadeUp::default();
    for (name, level, length) in SOUNDS {
        library.add(name, vec![level; (length * RATE / 1000) as usize]);
    }
    library
}

/// Everything as loud as possible.
pub(crate) fn full() -> SoundSettings {
    SoundSettings { music: 100, voices: 100, effects: 100, movies: 100, ..SoundSettings::default() }
}

struct Test {
    studio: Studio,
    step: u64,
    events: Vec<SoundEvent>,
    /// While it is paused, the clock of the game stands still.
    is_paused: bool,
}

impl Test {
    fn new(game: Game) -> Self {
        let mut studio = Studio::new(tables(game), Box::new(library()));
        studio.set(Setting::Player(full()));
        Self { studio, step: 0, events: Vec::new(), is_paused: false }
    }

    fn event(&mut self, event: SoundEvent) {
        self.events.push(event);
    }

    /// Lets 1/60 s pass and returns the level that is heard at its end on the left.
    fn tick(&mut self) -> f32 {
        if !self.is_paused {
            self.step += 1;
        }
        let out = self.studio.step(self.step, std::mem::take(&mut self.events));
        (out[799][0] * 100_000.0).round() / 100_000.0
    }

    /// The level after this time.
    fn after(&mut self, milliseconds: u32) -> f32 {
        let ticks = milliseconds * 60 / 1000;
        (0..ticks).map(|_| self.tick()).last().unwrap_or_default()
    }

    /// For each level that is heard in this time, how many milliseconds it lasts. Fades are left out.
    fn heard(&mut self, milliseconds: u32) -> Vec<(f32, u32)> {
        let mut heard: Vec<(f32, u32)> = Vec::new();
        for _ in 0..milliseconds * 60 / 1000 {
            let level = self.tick();
            match heard.last_mut() {
                Some((last, count)) if *last == level => *count += 1,
                _ => heard.push((level, 1)),
            }
        }
        heard.retain(|(_, count)| *count > 2);
        heard.into_iter().map(|(level, count)| (level, count * 1000 / 60)).collect()
    }
}

fn area(objects: Vec<SoundObject>) -> AreaSound {
    AreaSound {
        music: AreaMusic { day: 2, night: 3, battle: 1, delay_ms: 1000, playing: false, fighting: false },
        ambience: AreaAmbience { day: 1, night: 2, day_volume: 127, night_volume: 127, playing: false },
        objects,
        time: TimeOfDay { night: false, hour: 12 },
    }
}

fn enter(game: &mut Test, area: AreaSound) {
    game.event(SoundEvent::EnterArea(Box::new(area)));
}

fn assert_heard(heard: &[(f32, u32)], expected: &[(f32, u32)]) {
    assert_eq!(heard.len(), expected.len(), "{heard:?} instead of {expected:?}");
    for ((level, time), (expected_level, expected_time)) in heard.iter().zip(expected) {
        assert!((level - expected_level).abs() < 0.002, "{heard:?} instead of {expected:?}");
        assert!(time.abs_diff(*expected_time) <= 60, "{heard:?} instead of {expected:?}");
    }
}

#[test]
fn an_area_repeats_its_music_after_a_pause() {
    let mut game = Test::new(Game::K1);
    let mut area = area(Vec::new());
    area.music.playing = true;
    enter(&mut game, area);
    assert_heard(&game.heard(4500), &[(0.5, 2000), (0.0, 1000), (0.5, 1500)]);
    // A pause of the game changes nothing about it.
    game.event(SoundEvent::Music(MusicChange::Delay(500)));
    game.is_paused = true;
    game.event(SoundEvent::Mode(SoundMode::Paused));
    assert_heard(&game.heard(2500), &[(0.5, 530), (0.0, 530), (0.5, 1430)]);
}

#[test]
fn a_fight_replaces_the_music_and_ends_with_a_stinger() {
    let mut game = Test::new(Game::K1);
    let mut area = area(Vec::new());
    area.music.playing = true;
    enter(&mut game, area);
    game.after(500);
    game.event(SoundEvent::Music(MusicChange::Fight(true)));
    game.after(800);
    // Battle music has a pause of one second.
    assert_heard(&game.heard(2100), &[(0.125, 1000), (0.0, 1000), (0.125, 100)]);
    game.event(SoundEvent::Music(MusicChange::Fight(false)));
    let first = game.tick();
    assert!(first > 0.125 && first <= 0.1875, "the stinger begins at once: {first}");
    game.after(800);
    assert_heard(&game.heard(2500), &[(0.0, 1000), (0.5, 1500)]);
}

#[test]
fn another_track_starts_when_the_old_one_has_faded() {
    let mut game = Test::new(Game::K1);
    let mut area = area(Vec::new());
    area.music.playing = true;
    enter(&mut game, area);
    game.after(100);
    game.event(SoundEvent::Music(MusicChange::Night(1)));
    assert_eq!(game.after(300), 0.5, "the track of the night isn't heard");
    game.event(SoundEvent::Music(MusicChange::Day(3)));
    let middle = game.after(400);
    assert!((middle - 0.25).abs() < 0.02, "half way through the fade: {middle}");
    assert!((game.after(500) - 0.25).abs() < 0.01, "the new track");
    game.event(SoundEvent::Music(MusicChange::Play(false)));
    assert_eq!(game.after(3000), 0.0);
}

#[test]
fn the_background_goes_over_to_the_night_in_six_seconds() {
    let mut game = Test::new(Game::K1);
    let mut area = area(Vec::new());
    area.ambience.playing = true;
    enter(&mut game, area);
    assert_eq!(game.after(3000), 0.031_25, "it repeats");
    game.event(SoundEvent::TimeOfDay(TimeOfDay { night: true, hour: 23 }));
    let middle = game.after(3000);
    assert!((middle - 0.0156).abs() < 0.002, "{middle}");
    assert_eq!(game.after(3200), 0.015_63);
    game.event(SoundEvent::Ambience(AmbienceChange::NightVolume(0)));
    assert_eq!(game.after(100), 0.0);
    game.event(SoundEvent::Ambience(AmbienceChange::NightVolume(127)));
    game.event(SoundEvent::Room(RoomSound { environment: 0, ambience: 0.0 }));
    assert_eq!(game.after(1100), 0.0);
}

#[test]
fn leaving_an_area_lets_its_music_fade() {
    let mut game = Test::new(Game::K1);
    let mut area = area(vec![object(1, &["first"])]);
    (area.music.playing, area.ambience.playing) = (true, true);
    enter(&mut game, area);
    game.after(500);
    game.event(SoundEvent::LeaveArea);
    let level = game.after(400);
    assert!((0.25..0.3).contains(&level), "{level}");
    assert!((game.after(500) - 0.027).abs() < 0.005, "only the background is left");
    assert_eq!(game.after(6000), 0.0);
}

/// A sound object without a place that is heard with half of its level in K1.
fn object(id: u32, sounds: &[&str]) -> SoundObject {
    SoundObject {
        id: ObjectId::new(id),
        sounds: sounds.iter().map(|text| name(text)).collect(),
        place: Vec3::ZERO,
        active: true,
        positional: false,
        looping: false,
        continuous: false,
        random: false,
        random_place: false,
        volume: 127,
        volume_variation: 0,
        interval_ms: 0,
        interval_variation_ms: 0,
        pitch_variation: 0.5,
        fixed_variance: 1.0,
        reach: Reach { near: 1.0, far: 10.0 },
        times: SoundTimes::Always,
    }
}

#[test]
fn a_sound_object_goes_through_its_list_once() {
    let mut game = Test::new(Game::K1);
    let list = SoundObject { interval_ms: 500, ..object(1, &["first", "missing", "second", "third"]) };
    enter(&mut game, area(vec![list]));
    // A pause comes before the first sound and after each one that is followed by another. The missing one is left out.
    let expected = [(0.0, 500), (0.25, 100), (0.0, 1000), (0.125, 200), (0.0, 500), (0.0625, 100), (0.0, 1000)];
    assert_heard(&game.heard(3400), &expected);
}

#[test]
fn a_continuous_object_starts_over_and_stands_still_with_the_game() {
    let mut game = Test::new(Game::K1);
    let list = SoundObject { interval_ms: 300, continuous: true, ..object(1, &["first", "second"]) };
    enter(&mut game, area(vec![list]));
    let round = [(0.0, 300), (0.25, 100), (0.0, 300), (0.125, 200)];
    assert_heard(&game.heard(1800), &[round, round].concat());
    game.after(350);
    game.is_paused = true;
    game.event(SoundEvent::Mode(SoundMode::Paused));
    assert_eq!(game.after(2000), 0.0);
    game.is_paused = false;
    game.event(SoundEvent::Mode(SoundMode::Playing));
    // The clock of the object stood still, but its sound was cut off.
    assert_heard(&game.heard(560), &[(0.0, 350), (0.125, 200)]);
}

#[test]
fn a_single_continuous_sound_has_no_seam() {
    let mut game = Test::new(Game::K1);
    enter(&mut game, area(vec![SoundObject { continuous: true, ..object(1, &["first"]) }]));
    assert_heard(&game.heard(3000), &[(0.25, 3000)]);
    game.event(SoundEvent::Object(ObjectId::new(1), SoundObjectChange::Volume(0)));
    assert_eq!(game.after(100), 0.0);
    game.event(SoundEvent::Object(ObjectId::new(1), SoundObjectChange::Stop));
    game.event(SoundEvent::Object(ObjectId::new(1), SoundObjectChange::Volume(127)));
    assert_eq!(game.after(100), 0.0);
    game.event(SoundEvent::Object(ObjectId::new(1), SoundObjectChange::Play));
    assert_eq!(game.after(100), 0.25);
}

#[test]
fn a_looping_object_is_streamed_and_heard_in_its_reach() {
    let mut game = Test::new(Game::K1);
    let place = Vec3::new(100.0, 0.0, 0.0);
    let hum = SoundObject { looping: true, positional: true, place, ..object(7, &["first"]) };
    let gone = SoundObject { looping: true, ..object(8, &["missing"]) };
    enter(&mut game, area(vec![hum, gone]));
    assert_eq!(game.after(500), 0.0);
    game.event(SoundEvent::Object(ObjectId::new(7), SoundObjectChange::Place(Vec3::new(0.5, 0.0, 0.0))));
    let near = game.after(500);
    assert!((near - 0.5 * 0.05_f32.powf(0.3)).abs() < 1e-3, "it is on the right: {near}");
}

#[test]
fn objects_keep_their_hours() {
    let mut game = Test::new(Game::K1);
    let hours = SoundTimes::Hours(1 << 12);
    let day = SoundObject { continuous: true, times: SoundTimes::Day, ..object(1, &["second"]) };
    let noon = SoundObject { continuous: true, times: hours, ..object(2, &["third"]) };
    let night = SoundObject { continuous: true, times: SoundTimes::Night, ..object(3, &["first"]) };
    enter(&mut game, area(vec![day, noon, night]));
    assert_eq!(game.after(500), 0.1875);
    game.event(SoundEvent::TimeOfDay(TimeOfDay { night: false, hour: 13 }));
    assert_eq!(game.after(500), 0.125);
    game.event(SoundEvent::TimeOfDay(TimeOfDay { night: true, hour: 22 }));
    assert_eq!(game.after(500), 0.25);
}

#[test]
fn feet_sound_like_the_ground_and_wheels_make_no_steps() {
    let step = |feet, surface, stealthy| {
        let maker = Maker { role: Role::Controlled, size: 3 };
        let mut game = Test::new(Game::K1);
        game.event(SoundEvent::Footstep(Footstep { place: Vec3::new(0.0, 1.0, 0.0), feet, surface, maker, stealthy }));
        game.after(50)
    };
    assert_eq!(step(0, 1, false), 0.25);
    assert_eq!(step(1, 1, false), 0.125);
    assert_eq!(step(1, 1, true), 0.25, "whoever sneaks walks softly");
    assert_eq!(step(1, 0, false), 0.0, "this ground has no sound");
    assert_eq!(step(2, 1, false), 0.0);
    assert_eq!(step(9, 9, false), 0.0);
}

#[test]
fn a_creature_has_one_voice() {
    let mut game = Test::new(Game::K1);
    let maker = Maker { role: Role::Other, size: 3 };
    let call = |speaker, entry| {
        SoundEvent::Voice(Voice { speaker: ObjectId::new(speaker), place: Vec3::Y, set: 0, entry, maker })
    };
    game.event(call(5, 1));
    let one = game.after(100);
    assert!((one - 0.5 * 0.5_f32.powf(0.3)).abs() < 1e-3);
    game.event(call(5, 1));
    assert_eq!(game.after(100), one, "the second call cuts off the first");
    game.event(call(6, 1));
    assert!((game.after(100) - 2.0 * one).abs() < 1e-3);
    game.event(call(6, 0));
    assert_eq!(game.after(100), one, "a line that the set doesn't have still ends the last one");
}

#[test]
fn lines_and_barks_cut_off_their_own_kind() {
    let mut game = Test::new(Game::K2);
    game.event(SoundEvent::Line(Some(name("line"))));
    assert_eq!(game.after(100), 0.5);
    game.event(SoundEvent::Line(Some(name("night"))));
    assert_eq!(game.after(100), 0.25);
    game.event(SoundEvent::Line(None));
    assert_eq!(game.after(100), 0.0);

    let bark = Bark { name: name("line"), place: Vec3::Y };
    game.event(SoundEvent::Bark(ObjectId::new(1), Some(bark)));
    let heard = game.after(100);
    assert!(heard > 0.0);
    game.event(SoundEvent::Bark(ObjectId::new(2), None));
    assert_eq!(game.after(100), heard, "somebody else falls silent");
    game.event(SoundEvent::Bark(ObjectId::new(1), None));
    assert_eq!(game.after(100), 0.0);
}

#[test]
fn a_button_starts_its_sound_again() {
    let mut game = Test::new(Game::K2);
    game.event(SoundEvent::Interface(0));
    game.after(200);
    game.event(SoundEvent::Interface(0));
    assert_heard(&game.heard(600), &[(0.5, 300), (0.0, 300)]);
    game.event(SoundEvent::Interface(1));
    game.event(SoundEvent::Interface(200));
    assert_eq!(game.after(100), 0.0);
}

#[test]
fn started_sounds_last_until_they_are_stopped() {
    let mut game = Test::new(Game::K2);
    let id = SoundId { owner: ObjectId::new(3), slot: 1 };
    let sound = Sound {
        name: name("first"),
        group: SoundGroup::PlayerLoop,
        place: None,
        volume: 127,
        reach: None,
        variance: Some(0.0),
    };
    game.event(SoundEvent::Start(id, sound));
    assert_eq!(game.after(1000), 0.5);
    game.event(SoundEvent::Start(id, Sound { name: name("second"), ..sound }));
    assert_eq!(game.after(1000), 0.25, "it takes the place of the one before");
    game.event(SoundEvent::Change(id, SoundChange::Volume(0)));
    assert_eq!(game.after(100), 0.0);
    game.event(SoundEvent::Change(id, SoundChange::Volume(127)));
    game.event(SoundEvent::Change(id, SoundChange::Rate(9.0)));
    assert_eq!(game.after(100), 0.25);
    game.event(SoundEvent::Stop(id));
    assert_eq!(game.after(100), 0.0);
    game.event(SoundEvent::Play(sound));
    assert_heard(&game.heard(500), &[(0.5, 100), (0.0, 400)]);
}

#[test]
fn placed_voices_are_streamed_one_at_a_time() {
    let mut game = Test::new(Game::K1);
    let sound = Sound {
        name: name("n_growl"),
        group: SoundGroup::PlacedOnce,
        place: Some(Vec3::Y),
        volume: 127,
        reach: None,
        variance: None,
    };
    game.event(SoundEvent::Play(sound));
    game.event(SoundEvent::Play(sound));
    let level = game.after(100);
    assert!((level - 0.5 * 0.5_f32.powf(0.3)).abs() < 1e-3, "{level}");
    game.event(SoundEvent::Play(Sound { name: name("first"), ..sound }));
    assert!((game.after(50) - level - 0.25).abs() < 1e-3, "other sounds play beside it");
}

#[test]
fn menus_and_conversations_have_music_of_their_own() {
    let mut game = Test::new(Game::K1);
    game.event(SoundEvent::Music(MusicChange::Menu(Some(name("battle")))));
    assert_eq!(game.after(2500), 0.125, "it repeats");
    game.event(SoundEvent::Music(MusicChange::Loading(Some(name("sting")))));
    game.event(SoundEvent::Music(MusicChange::Menu(None)));
    let middle = game.after(250);
    assert!((middle - 0.125).abs() < 0.01, "half of the menu and all of the loading screen: {middle}");
    game.event(SoundEvent::Music(MusicChange::Loading(None)));
    assert_eq!(game.after(500), 0.0);
    game.event(SoundEvent::Music(MusicChange::Conversation(Some(name("battle")))));
    assert_heard(&game.heard(2000), &[(0.125, 1000), (0.0, 1000)]);
}

#[test]
fn a_script_sets_the_volume_of_the_music() {
    let mut game = Test::new(Game::K1);
    game.event(SoundEvent::Music(MusicChange::Volume(0.5)));
    game.event(SoundEvent::Music(MusicChange::Menu(Some(name("day")))));
    // It counts twice: as the player's setting and as the level of the group.
    let expected = 0.5 * 0.5 * 63.0 / 127.0;
    assert!((game.after(100) - expected).abs() < 1e-3);
}
