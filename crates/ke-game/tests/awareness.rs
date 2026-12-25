//! Whom creatures notice, and how scripts find each other.

mod common;

use common::{Code, Play, ran};
use ke_formats::{Game, TwoDa};
use ke_frame::ObjectId;
use ke_game::ai::Senses;
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind, Placeable};
use ke_math::Vec3;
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
fn a_creature_notices_the_player_at_once_and_hears_before_it_sees() {
    let mut play = Play::new(Game::K1);
    let id = watcher(&mut play, 0.0);
    let player = play.player(3.0);
    // It hears of it in the same step, before the lowest level has its turns.
    assert_eq!(play.step(), [ran("notice", id), ran("notice", id)]);
    assert_eq!(play.output.printed, [HEARD, SEEN].concat());
    assert_eq!(play.world.objects.get(id).map(|object| object.last.perceived), Some(player));
    assert_eq!(play.step(), [], "nothing changes any more");

    // Out of earshot, then out of sight. What is lost in one sense comes alone.
    play.world.objects.set_position(player, Vec3::new(8.0, 0.0, 0.0));
    play.step();
    assert_eq!(play.output.printed, INAUDIBLE);
    play.world.objects.set_position(player, Vec3::new(11.0, 0.0, 0.0));
    play.step();
    assert_eq!(play.output.printed, VANISHED);
    let noticed = play.world.objects.get(id).and_then(|object| object.creature()?.routine.senses.of(player));
    assert_eq!(noticed, None);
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
        object.creature_mut().expect("a creature").race = race;
    }
    play.world.objects.get_mut(asks).expect("it is there").faction = 1;
    play.player(4.0);

    assert_eq!(nearest(&mut play, asks, [(0, 5), NONE, NONE]), "droid", "race");
    assert_eq!(nearest(&mut play, asks, [(0, 7), NONE, NONE]), "other", "all races, but not the dead");
    assert_eq!(nearest(&mut play, asks, [(1, 1), NONE, NONE]), "player");
    // The creature's opinion counts: the other faction thinks 100 of this one, which thinks 50 of it.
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
    let waypoint = play.place(Kind::Waypoint, "waypoint", 0.0);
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
