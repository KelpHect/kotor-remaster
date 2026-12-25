//! What a place sounds and looks like: its music, the sounds in it, the time of day, fog and weather.

use crate::common;
use crate::common::place::{arrive, fields, name, placed, play_with_player};
use crate::common::{Code, Play, begin, install, load, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{ResId, ResType};
use ke_frame::{
    AmbienceChange, AreaMusic, AreaSound, Command, MusicChange, ObjectId, Precipitation, SoundEvent, SoundObjectChange,
    SoundTimes, StepInput, TimeOfDay,
};
use ke_game::area::Destination;
use ke_game::object::{Object, ObjectType};
use ke_game::{Content, Output, World, snapshot, step, trigger};
use ke_math::Vec3;
use ke_script::Action;

/// A module whose area has music and a sound, with a character on the way to it. Some fields of the area can be given.
fn play(header: &[(&str, Value)]) -> (Play, ObjectId) {
    let (mut play, player) = play_with_player();
    let numbers = [
        ("MusicDay", 5),
        ("MusicNight", 6),
        ("MusicBattle", 7),
        ("MusicDelay", 9000),
        ("AmbientSndDay", 8),
        ("AmbientSndNight", 9),
        ("AmbientSndDayVol", 60),
        ("AmbientSndNitVol", 70),
    ];
    let properties = fields(100, &numbers.map(|(label, number)| (label, Value::I32(number))));
    let lists = [
        ("UseTemplates", Value::U8(1)),
        ("AreaProperties", Value::Struct(properties)),
        ("Creature List", Value::List(vec![placed(4, "guard", "guard", 1.0)])),
        ("SoundList", Value::List(vec![placed(6, "", "hum", 20.0)])),
        ("WaypointList", Value::List(Vec::new())),
    ];
    let files = ["hum1", "hum2"].map(|file| fields(0, &[("Sound", name(file))]));
    let hum = [
        ("Tag", common::place::text("hum")),
        ("Sounds", Value::List(files.to_vec())),
        ("Volume", Value::U8(100)),
        ("Interval", Value::U32(2000)),
        ("Times", Value::U8(1)),
        ("MaxDistance", Value::F32(15.0)),
    ];
    let mut area = vec![("OnEnter", name("enter"))];
    area.extend(header.iter().cloned());
    let information = play_information();
    for (file, kind, structure) in [
        ("module", ResType::IFO, information),
        ("area", ResType::ARE, fields(u32::MAX, &area)),
        ("area", ResType::GIT, fields(u32::MAX, &lists)),
        ("hum", ResType::UTS, fields(u32::MAX, &hum)),
    ] {
        play.content.add(ResId::new(resref(file), kind), Gff::new(*b"GFF ", structure).write());
    }
    (play, player)
}

/// The night lasts from 18 to 6 o'clock, and an hour has two minutes.
fn play_information() -> Struct {
    let area = Value::List(vec![fields(6, &[("Area_Name", name("area"))])]);
    let numbers = [("Mod_DawnHour", 6), ("Mod_DuskHour", 18), ("Mod_MinPerHour", 2), ("Mod_StartHour", 13)];
    let mut structure = fields(u32::MAX, &numbers.map(|(label, number)| (label, Value::U8(number))));
    structure.set("Mod_Area_list", area);
    structure
}

/// Opens the module and gives back everything that the audio was told until a moment after the arrival.
fn open(play: &mut Play) -> Vec<SoundEvent> {
    ke_game::module::begin(&mut play.world, &play.content);
    ke_game::module::open(&mut play.world, &play.content, &Destination::entry(resref("first"))).expect("it opens");
    (0..10)
        .flat_map(|_| {
            play.step();
            play.output.sounds.clone()
        })
        .collect()
}

fn entered(events: &[SoundEvent]) -> &AreaSound {
    let [SoundEvent::EnterArea(sound)] = events else { panic!("one event expected: {events:?}") };
    sound
}

/// What the audio is told when a script runs on the area.
fn told(play: &mut Play, code: Code) -> Vec<SoundEvent> {
    let area = play.world.area.object;
    play.printed(area, code);
    play.output.sounds.clone()
}

/// The code that gives an action the area and a number.
fn of_area(action: Action, number: i32) -> Code {
    Code::new().int(number).object(0).call(action)
}

#[test]
fn an_area_is_heard_when_the_party_arrives_with_what_scripts_have_changed_before() {
    let (mut play, _) = play(&[]);
    // The area runs it for the guard, before the player is there. The second time nothing is new.
    let area = || Code::new().object(0);
    play.script(
        "enter",
        Code::new()
            .int(11)
            .with_call(area().call(Action::MusicBackgroundChangeNight))
            .with_call(area().call(Action::AmbientSoundStop))
            .end(),
    );
    let events = open(&mut play);
    let (first, rest) = events.split_first().expect("something is heard");
    let sound = entered(std::slice::from_ref(first));
    let music = AreaMusic { day: 5, night: 11, battle: 7, delay_ms: 9000, playing: true, fighting: false };
    assert_eq!(sound.music, music);
    assert_eq!((sound.ambience.day, sound.ambience.night_volume, sound.ambience.playing), (8, 70, false));
    assert_eq!(sound.time, TimeOfDay { night: false, hour: 13 });
    let [hum] = sound.objects.as_slice() else { panic!("one sound expected") };
    assert_eq!((hum.sounds.as_slice(), hum.place), (&[resref("hum1"), resref("hum2")][..], Vec3::X * 20.0));
    assert_eq!((hum.volume, hum.interval_ms, hum.times, hum.reach.near), (100, 2000, SoundTimes::Day, 10.0));
    assert!(hum.active && hum.positional && hum.fixed_variance == 1.0);
    // Then the area runs it for the player.
    assert_eq!(rest, [SoundEvent::Ambience(AmbienceChange::Play(false))]);
}

#[test]
fn scripts_change_the_music_and_the_audio_hears_of_what_is_new() {
    let (mut play, _) = play(&[]);
    open(&mut play);
    use MusicChange::{Battle, Day, Delay, Fight, Night, Play as Plays};
    for (action, number, change) in [
        (Action::MusicBackgroundChangeNight, 12, Night(12)),
        (Action::MusicBattleChange, 13, Battle(13)),
        (Action::MusicBackgroundSetDelay, 14, Delay(14)),
    ] {
        assert_eq!(told(&mut play, of_area(action, number)), [SoundEvent::Music(change)]);
        assert_eq!(told(&mut play, of_area(action, number)), [], "{action} for the second time");
    }
    for _ in 0..2 {
        let day = of_area(Action::MusicBackgroundChangeDay, 11);
        assert_eq!(told(&mut play, day), [SoundEvent::Music(Day(11))], "the track by day is always told");
        let stop = Code::new().object(0).call(Action::MusicBackgroundStop);
        assert_eq!(told(&mut play, stop), [SoundEvent::Music(Plays(false))]);
    }
    let fight = Code::new().object(0).call(Action::MusicBattlePlay);
    assert_eq!(told(&mut play, fight.clone()), [SoundEvent::Music(Fight(true))]);
    assert_eq!(told(&mut play, fight), []);
    let louder = Code::new().float(1.5).call(Action::SetMusicVolume);
    assert_eq!(told(&mut play, louder), [SoundEvent::Music(MusicChange::Volume(1.0))]);
    let area = play.world.area.object;
    let ask = |action| Code::new().object(0).call(action).call(Action::PrintInteger);
    let tracks = [
        Action::MusicBackgroundGetDayTrack,
        Action::MusicBackgroundGetNightTrack,
        Action::MusicBackgroundGetBattleTrack,
    ];
    let code = tracks.into_iter().fold(Code::new(), |code, action| code.with_call(ask(action)));
    assert_eq!(play.printed(area, code.clone()), ["11", "12", "13"]);
    let guard = play.world.objects.by_tag(b"guard")[0];
    assert_eq!(play.printed(guard, code), ["0", "0", "0"], "that is no area");
    assert_eq!(told(&mut play, of_area(Action::AmbientSoundSetDayVolume, 101)), [], "too loud");
    let quiet = SoundEvent::Ambience(AmbienceChange::DayVolume(20));
    assert_eq!(told(&mut play, of_area(Action::AmbientSoundSetDayVolume, 20)), [quiet]);
}

#[test]
fn scripts_change_sounds() {
    let (mut play, _) = play(&[]);
    open(&mut play);
    let hum = play.world.objects.by_tag(b"hum")[0];
    let mut told = |code: Code| {
        let printed = play.printed(hum, code);
        (printed, play.output.sounds.clone())
    };
    let event = |change| vec![SoundEvent::Object(hum, change)];
    let volume = || Code::new().object(0).call(Action::SoundObjectGetVolume).call(Action::PrintInteger);
    let set = |by| Code::new().int(by).object(0).call(Action::SoundObjectSetVolume).with_call(volume());
    assert_eq!(told(set(200)), (vec!["127".to_owned()], event(SoundObjectChange::Volume(127))));
    assert_eq!(told(set(300)), (vec!["127".to_owned()], Vec::new()), "that is no change");
    let stop = Code::new().float(3.0).object(0).call(Action::SoundObjectFadeAndStop);
    assert_eq!(told(stop).1, event(SoundObjectChange::Stop));
    let play_it = Code::new().object(0).call(Action::SoundObjectPlay);
    assert_eq!(told(play_it).1, event(SoundObjectChange::Play));
    let variance = Code::new().float(0.5).object(0).call(Action::SoundObjectSetFixedVariance);
    assert_eq!(told(variance).1, event(SoundObjectChange::FixedVariance(0.5)));
    let away = Code::new().float(3.0).float(0.0).float(-4.0).object(0).call(Action::SoundObjectSetPosition);
    let place = play.world.objects.get(hum).expect("it is there").position();
    play.printed(hum, away);
    let moved = play.world.objects.get(hum).expect("it is there").position();
    assert_ne!(place, moved);
    assert_eq!(play.output.sounds, [SoundEvent::Object(hum, SoundObjectChange::Place(moved))]);
    let area = play.world.area.object;
    assert_eq!(
        play.printed(area, volume()),
        [area.raw().to_string()],
        "the original gives back the number of the object"
    );
}

#[test]
fn an_area_falls_silent_and_plays_again_when_the_party_comes_back() {
    let (mut play, _) = play(&[]);
    open(&mut play);
    told(&mut play, of_area(Action::MusicBackgroundChangeDay, 11));
    told(&mut play, Code::new().object(0).call(Action::MusicBackgroundStop));
    told(&mut play, Code::new().object(0).call(Action::MusicBattlePlay));
    let mut go = |module: &str| {
        let commands = vec![Command::GoToModule { module: resref(module), waypoint: String::new() }];
        let input = StepInput { commands, ..StepInput::default() };
        step(&mut play.world, &play.content, &input, &mut play.output);
        assert_eq!(play.output.sounds, [SoundEvent::LeaveArea]);
        let destination = play.world.destination.clone().expect("the command asks for it");
        arrive(&mut play, &destination);
        play.world.area.music
    };
    assert_eq!(go("second").day, 5);
    let music = go("first");
    assert_eq!((music.day, music.playing, music.fighting), (11, true, false));
}

#[test]
fn the_time_of_day_goes_on_and_scripts_can_put_it_forward() {
    let (mut play, _) = play(&[]);
    open(&mut play);
    let phases = [Action::GetIsDay, Action::GetIsNight, Action::GetIsDawn, Action::GetIsDusk];
    let ask = || {
        phases
            .into_iter()
            .fold(Code::new(), |code, phase| code.with_call(Code::new().call(phase).call(Action::PrintInteger)))
    };
    let area = play.world.area.object;
    assert_eq!(play.printed(area, ask()), ["1", "0", "0", "0"]);
    let set = |hour: i32| Code::new().int(0).int(0).int(0).int(hour).call(Action::SetTime);
    assert_eq!(play.printed(area, set(17).with_call(ask())), ["1", "0", "0", "0"]);
    let night = |night, hour| SoundEvent::TimeOfDay(TimeOfDay { night, hour });
    assert_eq!(play.output.sounds, [night(false, 17)]);
    let mut events = Vec::new();
    for _ in 0..120 * 60 + 2 {
        play.step();
        events.append(&mut play.output.sounds);
    }
    assert_eq!(events, [night(true, 18)], "dusk belongs to the night");
    assert_eq!(play.printed(area, ask()), ["0", "0", "0", "1"]);
    assert_eq!(play.printed(area, set(6).with_call(ask())), ["0", "0", "1", "0"]);
}

/// How thick something falls now, in percent.
fn strength(play: &Play) -> Option<(Precipitation, i32)> {
    let weather = snapshot(&play.world, &play.content).area.weather?;
    Some((weather.kind, (weather.strength * 100.0).round() as i32))
}

#[test]
fn it_rains_and_snows_where_the_area_says_so_but_never_indoors() {
    let rain = ("ChanceRain", Value::I32(100));
    let (mut wet, _) = play(std::slice::from_ref(&rain));
    ke_game::module::open(&mut wet.world, &wet.content, &Destination::entry(resref("first"))).expect("it opens");
    let mut after = |steps: usize| {
        (0..steps).for_each(|_| drop(wet.step()));
        strength(&wet)
    };
    after(2);
    assert_eq!(after(180), Some((Precipitation::Rain, 50)), "it takes six seconds to begin");
    assert_eq!(after(180), Some((Precipitation::Rain, 100)));
    assert_eq!(after(60 * 301), Some((Precipitation::Rain, 100)), "with this chance it goes on for ever");

    let (mut dry, _) = play(&[rain, ("Flags", Value::U32(1))]);
    open(&mut dry);
    assert_eq!(strength(&dry), None);
    let (mut cold, _) = play(&[("ChanceSnow", Value::I32(100))]);
    open(&mut cold);
    assert_eq!(strength(&cold).map(|(kind, _)| kind), Some(Precipitation::Snow));
}

/// Whether something thunders, and then whether it is near.
fn thunder(event: &SoundEvent) -> Option<bool> {
    let SoundEvent::Play(sound) = event else { return None };
    sound.name.as_str().strip_prefix("as_wt_thunder").map(|kind| kind.starts_with("cl"))
}

#[test]
fn it_thunders_in_the_rain_and_a_flash_comes_with_what_is_near() {
    let (mut play, _) = play(&[("ChanceRain", Value::I32(100)), ("ChanceLightning", Value::I32(100))]);
    open(&mut play);
    let mut claps: Vec<(u64, bool)> = Vec::new();
    for _ in 0..60 * 300 {
        play.step();
        let step = play.world.clock.step();
        let flash = snapshot(&play.world, &play.content).area.weather.and_then(|weather| weather.flash);
        let is_new = flash.is_some_and(|flash| flash.since == step);
        for is_near in play.output.sounds.iter().filter_map(thunder) {
            assert_eq!(is_new, is_near, "in step {step}: {flash:?}");
            claps.push((step, is_near));
        }
        if let Some(flash) = flash {
            let leader = play.world.objects.get(play.world.party.leader()).expect("there is one").position();
            let aside = flash.position - leader;
            assert!(aside.z == 10.0 && aside.truncate().abs().max_element() < 10.0 && (1..=3).contains(&flash.number));
            assert!(step - flash.since <= 120, "its light is over after two seconds");
        }
    }
    for pair in claps.windows(2) {
        let [(first, has_flash), (next, _)] = [pair[0], pair[1]];
        let pause = next - first - if has_flash { 120 } else { 0 };
        assert!((300..=602).contains(&pause), "five to ten seconds: {pause}");
    }
    let near = claps.iter().filter(|(_, is_near)| *is_near).count();
    assert!(near > 5 && claps.len() - near > 5, "both kinds: {near} of {}", claps.len());
}

#[test]
fn a_script_colours_the_fog() {
    let color = Value::U32(0x00_30_20_10);
    let fog = [("SunFogOn", Value::U8(1)), ("SunFogColor", color), ("SunFogFar", Value::F32(50.0))];
    let (mut play, _) = play(&fog);
    open(&mut play);
    let fog = |play: &Play| snapshot(&play.world, &play.content).area.fog.expect("there is fog");
    assert_eq!((fog(&play).color * 255.0, fog(&play).far), (Vec3::new(16.0, 32.0, 48.0), 50.0));
    let area = play.world.area.object;
    let set = Code::new().float(0.0).float(1.0).float(0.5).object(0).call(Action::SetAreaFogColor);
    play.printed(area, set);
    assert_eq!(fog(&play).color * 255.0, Vec3::new(127.0, 255.0, 0.0));
}

/// Starts in a module, makes steps, and gives back what the audio was told.
fn listen(content: &Content, module: &str, steps: usize) -> (World, Vec<SoundEvent>) {
    let mut world = begin(content, module);
    let mut output = Output::default();
    let events = (0..steps).flat_map(|_| {
        step(&mut world, content, &StepInput::default(), &mut output);
        std::mem::take(&mut output.sounds)
    });
    let events = events.collect();
    (world, events)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_bridge_of_the_endar_spire_is_heard_room_by_room() {
    let content = load(&install("KOTOR_INSTALL"), "end_m01aa");
    let (mut world, events) = listen(&content, "end_m01aa", 60);
    let place = |event: &SoundEvent| matches!(event, SoundEvent::EnterArea(_) | SoundEvent::Room(_));
    let events: Vec<_> = events.iter().filter(|event| place(event)).collect();
    let [SoundEvent::EnterArea(area), SoundEvent::Room(_)] = events[..] else { panic!("{events:?}") };
    assert_eq!(area.objects.len(), world.objects.of_type(ObjectType::Sound).count());
    let room = snapshot(&world, &content).room;
    assert!(!room.is_empty());
    let leader = world.party.leader();
    let doors: Vec<Vec3> = world.objects.of_type(ObjectType::Door).map(Object::position).collect();
    let mut rooms = vec![room];
    for door in doors {
        trigger::jump(&mut world, leader, door);
        // The ship is under fire in a movie.
        let input = StepInput { commands: vec![Command::SkipMovie], ..StepInput::default() };
        step(&mut world, &content, &input, &mut Output::default());
        rooms.push(snapshot(&world, &content).room);
    }
    rooms.dedup();
    assert!(rooms.len() > 5, "the doors lead from room to room: {rooms:?}");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn it_rains_on_the_moon_of_the_second_game_but_not_in_its_caves() {
    let content = load(&install("KOTOR2_INSTALL"), "402dxn");
    let (mut world, events) = listen(&content, "402dxn", 60 * 7);
    assert!(events.iter().any(|event| thunder(event).is_some()));
    let leader = world.party.leader();
    let waypoints: Vec<Vec3> = world.objects.of_type(ObjectType::Waypoint).map(Object::position).collect();
    let mut seen = [0, 0];
    for waypoint in waypoints {
        trigger::jump(&mut world, leader, waypoint);
        step(&mut world, &content, &StepInput::default(), &mut Output::default());
        match snapshot(&world, &content).area.weather {
            Some(weather) => {
                assert_eq!((weather.kind, weather.strength), (Precipitation::Rain, 1.0));
                seen[0] += 1;
            }
            None => seen[1] += 1,
        }
    }
    assert!(seen[0] > 3 && seen[1] > 3, "places in the rain and in the dry: {seen:?}");
}
