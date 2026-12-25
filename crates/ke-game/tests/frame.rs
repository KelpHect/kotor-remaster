//! What the renderer and the screens get to see.

mod common;

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, Lyt, LytModel, ResId, ResType, TwoDa};
use ke_frame::{Fog, Motion};
use ke_game::object::{Creature, Door, Kind, Placeable};
use ke_game::{snapshot, view};
use ke_math::Vec3;
use ke_script::Action;

fn table(play: &mut Play, name: &str, text: &str) {
    let table = TwoDa::read(text.as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table);
}

fn world() -> Play {
    let mut play = Play::new(Game::K1);
    let rows = "0 S n_droid **** ****\n1 B p_unused p_body 1\n2 F n_alien **** ****\n";
    table(&mut play, "appearance", &format!("2DA V2.0\n\nmodeltype race modela normalhead\n{rows}"));
    table(&mut play, "heads", "2DA V2.0\n\nhead\n0 p_other\n1 p_head\n");
    table(&mut play, "genericdoors", "2DA V2.0\n\nmodelname\n0 door_a\n");
    table(&mut play, "placeables", "2DA V2.0\n\nmodelname hostile\n0 plc_box 0\n");
    play
}

#[test]
fn everything_that_has_a_model_is_in_the_picture() {
    let mut play = world();
    let creature = |appearance: i32| Kind::Creature(Box::new(Creature { appearance, ..Creature::default() }));
    let droid = play.place(creature(0), "droid", 3.0);
    let human = play.place(creature(1), "human", 1.0);
    let door = play.place(Kind::Door(Box::<Door>::default()), "door", 2.0);
    let thing = play.place(Kind::Placeable(Box::<Placeable>::default()), "box", 4.0);
    play.place(Kind::Waypoint(Box::default()), "waypoint", 0.0);
    play.place(creature(9), "a creature without a row", 5.0);
    play.world.objects.get_mut(droid).expect("it is there").orientation = Vec3::Y;

    let picture = snapshot(&play.world, &play.content);
    let seen: Vec<_> = picture.instances.iter().map(|instance| (instance.object, instance.model.as_str())).collect();
    assert_eq!(seen, [(human, "p_body"), (door, "door_a"), (droid, "n_droid"), (thing, "plc_box")]);
    let heads = &picture.instances[0].attachments;
    assert_eq!((heads[0].model, heads[0].node, heads.len()), (resref("p_head"), "headhook", 1));
    let place = picture.instances[2].place;
    assert_eq!((place.position.x, place.turn * Vec3::Y), (3.0, Vec3::Y), "a model looks along +Y by itself");
    let ahead = picture.instances[0].place.turn * Vec3::Y;
    assert!(ahead.distance(Vec3::X) < 1e-6, "{ahead:?}");
}

#[test]
fn an_area_has_the_fog_of_its_time_of_day() {
    let mut play = world();
    let area = |night: u8| {
        let mut area = Struct::new(u32::MAX);
        area.set("IsNight", Value::U8(night));
        area.set("DynAmbientColor", Value::U32(0x00ff_0000));
        area.set("SunFogOn", Value::U8(1));
        area.set("SunFogColor", Value::U32(0x0000_00ff));
        area.set("SunFogNear", Value::F32(5.0));
        area.set("SunFogFar", Value::F32(80.0));
        Gff::new(*b"ARE ", area)
    };
    let settings = |play: &mut Play, night: u8| {
        play.world.area.name = resref("area");
        play.content.add(ResId::new(resref("area"), ResType::ARE), area(night).write());
        snapshot(&play.world, &play.content).area
    };
    let day = settings(&mut play, 0);
    assert_eq!(day.ambient, Vec3::Z, "blue is the highest of the three bytes");
    assert_eq!(day.fog, Some(Fog { color: Vec3::X, near: 5.0, far: 80.0 }));
    assert_eq!(settings(&mut play, 1).fog, None);
}

#[test]
fn the_screens_see_the_party_with_its_leader_first() {
    let mut play = world();
    let player = play.player(0.0);
    let friend = play.creature("friend", 1.0);
    play.world.party.join(friend);
    play.world.objects.get_mut(friend).expect("it is there").max_hit_points = 30;
    let view = view(&play.world, &play.content, &play.output);
    let party: Vec<_> = view.party.iter().map(|member| (member.object, member.max_hit_points)).collect();
    assert_eq!(party, [(player, 1), (friend, 30)]);
}

#[test]
fn rooms_play_their_loops_from_the_start_and_those_of_scripts_from_then_on() {
    let mut play = world();
    let player = play.player(3.0);
    play.world.area.name = resref("area");
    let room = |model| LytModel { model: resref(model), position: Vec3::ZERO };
    let layout = Lyt { rooms: vec![room("room_a"), room("room_b")], ..Lyt::default() };
    play.content.insert(ResId::new(resref("area"), ResType::LYT), layout);
    let begin = |room, number| Code::new().int(number).string(room).call(Action::PlayRoomAnimation);
    play.step();
    play.printed(player, begin("Room_B", 2).with_call(begin("room_b", 12)).with_call(begin("nowhere", 1)));
    play.printed(player, begin("room_b", 2));

    let picture = snapshot(&play.world, &play.content);
    assert_eq!(picture.focus, Vec3::X * 3.0, "the leader");
    let rooms: Vec<_> = picture.rooms.iter().map(|room| (room.model.as_str(), clips(&room.motions))).collect();
    let own = [("animloop1", 0), ("animloop2", 0), ("animloop3", 0)];
    let all = [own.as_slice(), &[("scriptloop02", 2), ("scriptloop12", 2)]].concat();
    assert_eq!(rooms, [("room_a", own.to_vec()), ("room_b", all)]);
    assert!(picture.rooms[1].motions.iter().all(|motion| motion.looping && motion.overlay));
}

/// The clips with the steps in which they began.
fn clips(motions: &[Motion]) -> Vec<(&str, u64)> {
    motions.iter().map(|motion| (motion.clip.as_str(), motion.since)).collect()
}

#[test]
fn what_a_script_takes_away_fades_out_of_the_picture() {
    let mut play = world();
    let thing = play.place(Kind::Placeable(Box::default()), "box", 4.0);
    let destroy = Code::new().int(0).float(0.0).int(0).float(0.0).object(0).call(Action::DestroyObject);
    play.printed(thing, destroy);
    let seen = |play: &Play| {
        let picture = snapshot(&play.world, &play.content);
        picture.instances.iter().find(|instance| instance.object == thing).map(|instance| instance.opacity)
    };
    let mut course = vec![seen(&play)];
    (0..4).for_each(|_| {
        (0..30).for_each(|_| drop(play.step()));
        course.push(seen(&play));
    });
    assert_eq!(course.last(), Some(&None), "{course:?}");
    let course: Vec<f32> = course.into_iter().flatten().collect();
    assert!(course.len() > 2 && course.is_sorted_by(|before, after| before > after), "{course:?}");
}
