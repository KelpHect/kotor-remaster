//! The map: what of it the party sees, where things are on it, the notes, and why the party can't be chosen there.

use crate::common::place::{add_module, arrive, fields, placed, play_with_player};
use crate::common::{Code, Play, begin, install, load, resref};
use ke_formats::gff::{Gff, LocString, Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{MapView, ObjectId, StepInput, Words};
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object};
use ke_game::{Output, World, module, step, trigger, view};
use ke_math::Vec3;
use ke_script::Action;

/// Two points of the area that lie in the upper left and in the lower right corner of its map.
type Corners = [[f32; 2]; 2];

/// On this map x goes to the right and y up, one metre for each of the 440 by 256 units of K1.
const UPRIGHT: Corners = [[0.0, 256.0], [440.0, 0.0]];

/// Gives the area of the made-up module a map of eight columns.
fn add_map(play: &mut Play, axis: i32, [first, second]: Corners) {
    let mut map = fields(0, &[("MapResX", Value::I32(8)), ("NorthAxis", Value::I32(axis))]);
    for (label, value) in [
        ("MapPt1X", 0.0),
        ("MapPt1Y", 0.0),
        ("MapPt2X", 1.0),
        ("MapPt2Y", 1.0),
        ("WorldPt1X", first[0]),
        ("WorldPt1Y", first[1]),
        ("WorldPt2X", second[0]),
        ("WorldPt2Y", second[1]),
    ] {
        map.set(label, Value::F32(value));
    }
    let words = LocString { strref: Some(77), texts: Vec::new() };
    let header = fields(u32::MAX, &[("Name", Value::LocString(words)), ("Map", Value::Struct(map))]);
    play.content.add(ResId::new(resref("area"), ResType::ARE), Gff::new(*b"ARE ", header).write());
    play.content.insert_texture(resref("lbl_maparea"));
}

/// Changes the file with the objects of the made-up area.
fn set_objects(play: &mut Play, label: &str, value: Value) {
    let lists = fields(u32::MAX, &[("UseTemplates", Value::U8(1)), (label, value)]);
    play.content.add(ResId::new(resref("area"), ResType::GIT), Gff::new(*b"GIT ", lists).write());
}

/// The player in the made-up module at x = 100, y = 0, which has that map.
fn on_the_map() -> (Play, ObjectId) {
    let (mut play, player) = play_with_player();
    add_map(&mut play, 0, UPRIGHT);
    arrive(&mut play, &Destination::entry(resref("module")));
    (play, player)
}

fn map(play: &Play) -> MapView {
    view(&play.world, &play.content, &play.output).map.expect("there is always one")
}

/// The numbers of the corners that the party has seen. A row has nine of them.
fn seen(play: &Play) -> Vec<usize> {
    let map = map(play);
    let seen = map.seen.iter().enumerate().filter(|(_, is_seen)| **is_seen);
    seen.map(|(corner, _)| corner).collect()
}

#[test]
fn the_party_uncovers_the_map_where_it_goes() {
    let (mut play, player) = on_the_map();
    let whole = map(&play);
    assert_eq!((whole.area, whole.picture.as_deref()), (Words::Number(77), Some("lbl_maparea")));
    assert_eq!((whole.cells, whole.seen.len(), whole.members), ([8, 4], 45, vec![Some([100, 256])]));
    // It stands nearest to the third corner of the last row, and sees one more on each side and above.
    assert_eq!(seen(&play), [29, 37, 38, 39]);
    trigger::jump(&mut play.world, player, Vec3::new(265.0, 192.0, 0.0));
    play.step();
    assert_eq!(seen(&play), [5, 13, 14, 15, 23, 29, 37, 38, 39]);
    // Off the map there is nothing to uncover.
    trigger::jump(&mut play.world, player, Vec3::new(500.0, 0.0, 0.0));
    play.step();
    assert_eq!((seen(&play).len(), map(&play).members), (9, vec![None]));
}

#[test]
fn an_area_turned_on_its_map_turns_who_walks_there() {
    // How the maps of the games lie, and where somebody is on them who went 30 metres along x and 10 along y from the middle.
    let turned: [(i32, Corners, [i32; 2], f32); 4] = [
        (0, UPRIGHT, [250, 118], 0.0),
        (1, [[0.0, -256.0], [-440.0, 0.0]], [190, 138], 180.0),
        (2, [[0.0, 440.0], [-256.0, 0.0]], [210, 98], 90.0),
        (3, [[0.0, -440.0], [256.0, 0.0]], [230, 158], 270.0),
    ];
    for (axis, corners, place, heading) in turned {
        let (mut play, player) = play_with_player();
        add_map(&mut play, axis, corners);
        arrive(&mut play, &Destination::entry(resref("module")));
        let [x, y] = [0, 1].map(|axis| f32::midpoint(corners[0][axis], corners[1][axis]));
        trigger::jump(&mut play.world, player, Vec3::new(x + 30.0, y + 10.0, 0.0));
        play.object(player).orientation = Vec3::X;
        let view = map(&play);
        assert_eq!(view.members, [Some(place)], "turned by {axis}");
        assert_eq!((view.heading, f32::from(view.turn)), (heading, heading), "turned by {axis}");
        play.object(player).orientation = Vec3::Y;
        assert_eq!(map(&play).heading, (heading + 90.0) % 360.0, "turned by {axis}");
    }
}

/// A waypoint of the area file with a note.
fn note(tag: &str, x: f32, words: &str, is_shown: bool) -> Struct {
    let mut waypoint = placed(5, tag, "", x);
    let words = LocString { strref: None, texts: vec![(0, words.as_bytes().to_vec())] };
    waypoint.set("HasMapNote", Value::U8(1));
    waypoint.set("MapNoteEnabled", Value::U8(is_shown.into()));
    waypoint.set("MapNote", Value::LocString(words));
    waypoint
}

#[test]
fn a_note_is_there_once_a_script_has_put_it_there_and_the_party_has_seen_the_place() {
    let (mut play, player) = play_with_player();
    add_map(&mut play, 0, UPRIGHT);
    let notes = vec![
        note("near", 90.0, "Near", true),
        note("hidden", 120.0, "Hidden", false),
        note("far", 300.0, "Far", true),
        placed(5, "without", "", 100.0),
    ];
    set_objects(&mut play, "WaypointList", Value::List(notes));
    arrive(&mut play, &Destination::entry(resref("module")));
    let read = |play: &Play| -> Vec<(String, [i32; 2])> {
        let words = |words: Words| if let Words::Own(words) = words { words } else { String::new() };
        map(play).notes.into_iter().map(|note| (words(note.text), note.place)).collect()
    };
    assert_eq!(read(&play), [("Near".to_owned(), [90, 256])]);
    // The one without a note doesn't get one.
    for tag in ["hidden", "without"] {
        let waypoint = Code::new().int(1).int(0).string(tag).call(Action::GetObjectByTag);
        play.printed(player, waypoint.call(Action::SetMapPinEnabled));
    }
    // The last one of the area comes first.
    assert_eq!(read(&play), [("Hidden".to_owned(), [120, 256]), ("Near".to_owned(), [90, 256])]);
    trigger::jump(&mut play.world, player, Vec3::new(300.0, 0.0, 0.0));
    play.step();
    assert_eq!(read(&play).len(), 3);
}

#[test]
fn scripts_show_a_part_of_the_map_or_all_of_it() {
    let (mut play, player) = on_the_map();
    let reveal =
        |radius: i32, x: f32, y: f32| Code::new().int(radius).float(x).float(y).float(0.0).call(Action::RevealMap);
    play.printed(player, reveal(2, 440.0, 256.0));
    assert_eq!(seen(&play), [6, 7, 8, 16, 17, 26, 29, 37, 38, 39]);
    play.printed(player, reveal(-1, 0.0, 0.0));
    assert_eq!(seen(&play).len(), 45);
}

#[test]
fn a_saved_map_counts_when_it_is_the_same_one() {
    let saved = |columns: i32, rows: i32| {
        let words = [1_u32 | 1 << 31, 1];
        let words = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let size = [("AreaMapResX", Value::I32(columns)), ("AreaMapResY", Value::I32(rows))];
        let mut map = fields(0, &size);
        map.set("AreaMapDataSize", Value::U32(8));
        map.set("AreaMapData", Value::Binary(words));
        Value::Struct(map)
    };
    for (columns, rows, expected) in [(8, 4, vec![0, 29, 31, 32, 37, 38, 39]), (9, 4, vec![29, 37, 38, 39])] {
        let (mut play, _) = play_with_player();
        add_map(&mut play, 0, UPRIGHT);
        set_objects(&mut play, "AreaMap", saved(columns, rows));
        arrive(&mut play, &Destination::entry(resref("module")));
        assert_eq!(seen(&play), expected, "{columns} columns and {rows} rows");
    }
}

#[test]
fn an_area_without_a_picture_has_no_map_but_a_name() {
    let (mut play, _) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("module")));
    assert_eq!(map(&play), MapView { members: Vec::new(), ..MapView::default() });
}

#[test]
fn a_map_of_k2_is_larger_and_can_be_jammed() {
    let mut play = Play::new(Game::K2);
    add_module(&mut play);
    add_map(&mut play, 0, [[0.0, 294.0], [588.0, 0.0]]);
    let player = Object::new(Kind::Creature(Box::<Creature>::default()), "player");
    let player = module::add_player(&mut play.world, player);
    arrive(&mut play, &Destination::entry(resref("module")));
    assert_eq!((map(&play).cells, map(&play).members), ([8, 4], vec![Some([100, 294])]));
    assert!(!map(&play).is_jammed);
    play.printed(player, Code::new().int(1).call(Action::DisableMap));
    assert!(map(&play).is_jammed);
}

#[test]
fn the_party_can_be_chosen_only_where_it_is_together_and_free_to_go() {
    let (mut play, _) = on_the_map();
    assert_eq!(map(&play).choice_refusal, None);
    let companion = play.creature("companion", 131.0);
    play.world.party.join(companion);
    assert_eq!(map(&play).choice_refusal, Some(38_452));
    trigger::jump(&mut play.world, companion, Vec3::new(129.0, 0.0, 0.0));
    assert_eq!(map(&play).choice_refusal, None);
    play.world.area.unescapable = true;
    assert_eq!(map(&play).choice_refusal, Some(38_451));
}

/// Whoever arrives in a module of the games is on its map, and everything around has been seen.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn the_maps_of_the_games_lie_where_the_party_walks() {
    let modules = [
        ("KOTOR_INSTALL", vec!["end_m01aa", "tar_m02aa", "tar_m05aa", "danm13", "manm26ab", "korr_m39aa", "unk_m44ab"]),
        ("KOTOR2_INSTALL", vec!["101per", "105per", "151har", "262tel", "303nar", "504ond", "650dan"]),
    ];
    for (variable, names) in modules {
        let install = install(variable);
        for name in names {
            let content = load(&install, name);
            let (mut world, mut output) = (begin(&content, name), Output::default());
            let has_arrived = |world: &World| world.objects.placed().contains(&world.party.leader());
            for _ in 0..200 {
                let is_there = has_arrived(&world);
                step(&mut world, &content, &StepInput::default(), &mut output);
                if is_there {
                    break;
                }
            }
            let map = view(&world, &content, &output).map.expect("there is always one");
            assert!(map.picture.is_some(), "{name} has a map");
            assert!(map.members.first().is_some_and(Option::is_some), "{name}: the leader is on it");
            assert!(map.seen.iter().filter(|is_seen| **is_seen).count() >= 3, "{name}: it has seen something");
        }
    }
}
