//! Whom creatures notice, and how scripts find each other.

use std::sync::Arc;

use crate::common::{Code, Play, ran, resref, wall};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, Lyt, LytModel, ResId, ResType, TwoDa, WalkBox, WalkBoxContent, WalkFace, Walkmesh};
use ke_frame::ObjectId;
use ke_game::Clock;
use ke_game::ai::Senses;
use ke_game::event::{Event, What};
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind, Placeable};
use ke_math::Vec3;
use ke_rules::Race;
use ke_script::Action;

/// A creature that sees 10 metres far and hears 5, and has a script for noticing others that prints how.
fn watcher(play: &mut Play, x: f32) -> ObjectId {
    let print = |action: Action| Code::new().call(action).call(Action::PrintInteger);
    let script = print(Action::GetLastPerceptionSeen)
        .with_call(print(Action::GetLastPerceptionHeard))
        .with_call(print(Action::GetLastPerceptionVanished))
        .with_call(print(Action::GetLastPerceptionInaudible))
        .end();
    play.script("notice", script);
    let id = play.creature("watcher", x);
    play.hook(id, Hook::Notice, "notice");
    let creature = play.world.objects.get_mut(id).and_then(|object| object.creature_mut()).expect("a creature");
    creature.routine.senses = Senses::new(10.0, 5.0);
    id
}

const SEEN: [&str; 4] = ["1", "0", "0", "0"];
const HEARD: [&str; 4] = ["0", "1", "0", "0"];
const VANISHED: [&str; 4] = ["0", "0", "1", "0"];
const INAUDIBLE: [&str; 4] = ["0", "0", "0", "1"];

#[test]
fn nobody_looks_for_the_player_in_the_first_seconds_of_a_day() {
    let mut play = Play::new(Game::K1);
    let id = watcher(&mut play, 0.0);
    play.player(3.0);
    let first = (1..).find(|_| !play.step().is_empty()).expect("it looks sometime");
    assert_eq!((first, play.output.printed.len()), (240, 8), "four seconds after midnight");
    assert_eq!(play.world.objects.get(id).map(|object| object.last.perceived.is_valid()), Some(true));
}

#[test]
fn a_creature_notices_the_player_at_once_and_hears_before_it_sees() {
    let mut play = Play::new(Game::K1);
    play.world.clock = Clock::starting_at(13, 2);
    let id = watcher(&mut play, 0.0);
    let player = play.player(3.0);
    // It hears of it in the same step, before the lowest level has its turns.
    assert_eq!(play.step(), [ran("notice", id), ran("notice", id)]);
    assert_eq!(play.output.printed, [HEARD, SEEN].concat());
    assert_eq!(play.world.objects.get(id).map(|object| object.last.perceived), Some(player));
    assert_eq!(play.step(), [], "nothing changes any more");

    // As long as it sees the player it doesn't ask whether it hears him, too.
    play.world.objects.set_position(player, Vec3::new(8.0, 0.0, 0.0));
    assert_eq!(play.step(), []);
    play.world.objects.set_position(player, Vec3::new(11.0, 0.0, 0.0));
    play.step();
    assert_eq!(play.output.printed, [INAUDIBLE, VANISHED].concat());
    let noticed = play.world.objects.get(id).and_then(|object| object.creature()?.routine.senses.of(player));
    assert_eq!(noticed, None);
    for x in [8.0, 3.0] {
        play.world.objects.set_position(player, Vec3::new(x, 0.0, 0.0));
        play.step();
        assert_eq!(play.output.printed, if x == 8.0 { &SEEN[..] } else { &[] }, "{x} metres away");
    }
}

#[test]
fn a_shut_door_hides_who_stands_behind_it() {
    let mut play = Play::new(Game::K1);
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor\n");
    let aside = Walkmesh { position: Vec3::new(0.0, 50.0, 0.0), ..Arc::unwrap_or_clone(wall()) };
    for (state, mesh) in [("dor0", wall()), ("dor1", aside.clone().into()), ("dor2", aside.into())] {
        play.content.insert(ResId::new(resref(state), ResType::DWK), mesh);
    }
    let door = play.place(Kind::Door(Box::default()), "door", 4.0);
    watcher(&mut play, 0.0);
    play.player(8.0);
    assert_eq!(play.step(), []);
    let due = play.world.clock.now();
    play.world.events.post(Event { due, caller: door, target: door, what: What::Open });
    let (_, runs) = play.until_something_runs();
    assert_eq!((runs.len(), &play.output.printed[..]), (1, &SEEN.map(String::from)[..]));
}

#[test]
fn creatures_look_for_each_other_only_every_four_seconds() {
    let mut play = Play::new(Game::K1);
    let id = watcher(&mut play, 0.0);
    play.creature("other", 3.0);
    play.player(100.0);
    let (_, runs) = play.until_something_runs();
    assert_eq!(runs, [ran("notice", id), ran("notice", id)]);
    // The first turn only starts the clock, the look comes four seconds later, and its signals a step after it.
    let now = play.world.clock.now().millis();
    assert!((8000..8100).contains(&now), "{now}");
}

/// Runs a script on an object and gives back what it printed.
/// The tag of the nearest creature that fulfils up to three conditions.
fn nearest(play: &mut Play, from: ObjectId, conditions: [(i32, i32); 3]) -> String {
    let [first, second, third] = conditions;
    let code =
        Code::new().int(third.1).int(third.0).int(second.1).int(second.0).int(1).object(0).int(first.1).int(first.0);
    play.printed(from, code.call(Action::GetNearestCreature).call(Action::GetTag).call(Action::PrintString)).concat()
}

#[test]
fn the_nearest_creature_is_found_by_its_nature_and_side() {
    const NONE: (i32, i32) = (-1, -1);
    let mut play = Play::new(Game::K1);
    let table = "2DA V2.0\n\nlabel a b\n0 Player 100 0\n1 a 100 50\n2 b 100 100\n";
    play.world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let asks = play.creature("asks", 0.0);
    // Near to far: a dead one, one of the other faction, a droid of the same faction, the player.
    let near = ["dead", "other", "droid"].map(|tag| play.creature(tag, 1.0));
    for (id, (x, faction, race, points)) in near.into_iter().zip([(1.0, 1, 6, 0), (2.0, 2, 6, 5), (3.0, 1, 5, 5)]) {
        play.world.objects.set_position(id, Vec3::new(x, 0.0, 0.0));
        let object = play.world.objects.get_mut(id).expect("it is there");
        (object.faction, object.hit_points) = (faction, points);
        object.creature_mut().expect("a creature").sheet.race = Race(race);
    }
    play.world.objects.get_mut(asks).expect("it is there").faction = 1;
    play.player(4.0);

    assert_eq!(nearest(&mut play, asks, [(0, 5), NONE, NONE]), "droid", "race");
    assert_eq!(nearest(&mut play, asks, [(0, 7), NONE, NONE]), "other", "all races, but not the dead");
    assert_eq!(nearest(&mut play, asks, [(1, 1), NONE, NONE]), "player");
    // The opinion of the one who asks counts: it thinks 100 of the other faction, which thinks 50 of it.
    assert_eq!(nearest(&mut play, asks, [(3, 0), NONE, NONE]), "other", "friends");
    assert_eq!(nearest(&mut play, asks, [(3, 0), (0, 5), NONE]), "droid", "a friend and a droid");
    assert_eq!(nearest(&mut play, asks, [(3, 1), NONE, NONE]), "", "no enemies");
    assert_eq!(nearest(&mut play, asks, [(4, 1), NONE, NONE]), "", "being alive as the first condition finds nobody");
    assert_eq!(nearest(&mut play, asks, [(1, 0), (4, 1), NONE]), "other", "and means nothing as a later one");
}

#[test]
fn doors_and_ground_have_sides_too_but_waypoints_do_not() {
    let mut play = Play::new(Game::K1);
    let creature = play.creature("creature", 0.0);
    let waypoint = play.place(Kind::Waypoint(Box::default()), "waypoint", 0.0);
    play.world.objects.get_mut(creature).expect("it is there").faction = 3;
    // A compiled script can only name itself, so each object asks about itself.
    let own = || Code::new().object(0).call(Action::GetStandardFaction).call(Action::PrintInteger);
    assert_eq!(play.printed(creature, own()), ["3"]);
    assert_eq!(play.printed(waypoint, own()), ["-1"]);
}

#[test]
fn a_footlocker_is_nobody_s_enemy() {
    let mut play = Play::new(Game::K1);
    let table = "2DA V2.0\n\nlabel a\n0 Player 0\n1 a 100\n";
    play.world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let creature = play.creature("creature", 0.0);
    for (tag, hostile) in [("footlocker", false), ("turret", true)] {
        let thing = Placeable { hostile, ..Placeable::default() };
        let id = play.place(Kind::Placeable(Box::new(thing)), tag, 1.0);
        play.world.objects.get_mut(id).expect("it is there").faction = 1;
    }
    let ask = |tag: &str| {
        let code = Code::new().object(0).int(0).string(tag).call(Action::GetObjectByTag);
        code.call(Action::GetIsEnemy).call(Action::PrintInteger)
    };
    assert_eq!(play.printed(creature, ask("footlocker")), ["0"]);
    assert_eq!(play.printed(creature, ask("turret")), ["1"]);
}

/// Gives the area two rooms that are nothing but the two sides of a wall across the x axis.
fn add_wall(play: &mut Play, x: f32) {
    let corner = |y: f32, z: f32| Vec3::new(x, y, z);
    let side = |faces: [[u32; 3]; 2]| {
        let vertices = vec![corner(5.0, 0.0), corner(-5.0, 0.0), corner(-5.0, 3.0), corner(5.0, 3.0)];
        let boxed = |content| WalkBox { min: vertices[1], max: vertices[3], content };
        let both = WalkBoxContent::Boxes { children: [1, 2], first_when: 0 };
        Arc::new(Walkmesh {
            in_area: true,
            position: Vec3::ZERO,
            use_points: [Vec3::ZERO; 2],
            faces: faces.map(|vertices| WalkFace { vertices, surface: 1, normal: Vec3::X, distance: 0.0 }).to_vec(),
            boxes: vec![boxed(both), boxed(WalkBoxContent::Face(0)), boxed(WalkBoxContent::Face(1))],
            vertices,
            neighbours: Vec::new(),
            borders: Vec::new(),
        })
    };
    let rooms = ["west", "east"].map(|room| LytModel { model: resref(room), position: Vec3::ZERO });
    let layout = Lyt { rooms: rooms.to_vec(), ..Lyt::default() };
    let surfaces = TwoDa::read(b"2DA V2.0\n\nlineofsight\n0 0\n1 1\n").expect("a table");
    let mut area = Struct::new(6);
    area.set("Area_Name", Value::ResRef(b"area".to_vec()));
    let mut information = Struct::new(u32::MAX);
    information.set("Mod_Area_list", Value::List(vec![area]));
    let id = |name: &str, kind: ResType| ResId::new(resref(name), kind);
    play.content.add(id("module", ResType::IFO), Gff::new(*b"IFO ", information).write());
    play.content.insert(id("area", ResType::LYT), layout);
    play.content.insert(id("west", ResType::WOK), side([[0, 1, 2], [0, 2, 3]]));
    play.content.insert(id("east", ResType::WOK), side([[2, 1, 0], [3, 2, 0]]));
    play.content.insert(id("surfacemat", ResType::TWO_DA), surfaces);
}

/// Walls stop the view of everybody but the player's character, and nobody's hearing.
#[test]
fn a_wall_hides_the_player_who_can_still_be_heard() {
    let mut play = Play::new(Game::K1);
    add_wall(&mut play, 2.0);
    let west = watcher(&mut play, 0.0);
    let player = play.player(4.0);
    let sees = |play: &Play, observer: ObjectId, other: ObjectId| {
        let creature = play.world.objects.get(observer).and_then(|object| object.creature()).expect("a creature");
        creature.routine.senses.of(other).map(|noticed| (noticed.seen, noticed.heard))
    };
    play.world.objects.get_mut(player).and_then(|object| object.creature_mut()).expect("a creature").routine.senses =
        Senses::new(10.0, 5.0);
    for _ in 0..600 {
        play.step();
    }
    assert_eq!(sees(&play, west, player), Some((false, true)));
    assert_eq!(sees(&play, player, west), Some((true, true)));
    play.world.objects.set_position(player, Vec3::new(1.0, 0.0, 0.0));
    play.step();
    play.step();
    assert_eq!(sees(&play, west, player), Some((true, true)), "on the same side of the wall");
}
