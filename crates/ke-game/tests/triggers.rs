//! Who hears of a creature that walks around, and in which order.

mod common;

use common::{Code, Play, nothing, ran};
use ke_formats::Game;
use ke_frame::ObjectId;
use ke_game::area;
use ke_game::object::{Hook, Kind};
use ke_game::trigger::{Region, jump, walk};
use ke_math::Vec3;
use ke_script::Action;

/// A square of ground from `west` to `east`, ten metres to the north and to the south.
fn strip(west: f32, east: f32) -> [(f32, f32); 4] {
    [(west, -10.0), (east, -10.0), (east, 10.0), (west, 10.0)]
}

fn at(x: f32, y: f32) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

/// Adds a trigger whose scripts are called after it.
fn trigger(play: &mut Play, tag: &str, west: f32, east: f32) -> ObjectId {
    let id = play.ground(Kind::Trigger(Box::default()), tag, &strip(west, east));
    for (hook, name) in [(Hook::Enter, "in"), (Hook::Exit, "out")] {
        let script = format!("{name}_{tag}");
        play.script(&script, nothing());
        play.hook(id, hook, &script);
    }
    id
}

/// Which scripts ran in the next step.
fn heard(play: &mut Play) -> Vec<String> {
    play.step().into_iter().map(|(script, _)| script).collect()
}

#[test]
fn a_trigger_hears_who_comes_and_who_goes() {
    let mut play = Play::new(Game::K1);
    let id = trigger(&mut play, "a", 10.0, 20.0);
    let creature = play.creature("walker", 0.0);
    walk(&mut play.world, creature, at(9.9, 0.0));
    assert_eq!(play.step(), [], "nobody is there yet");
    walk(&mut play.world, creature, at(10.1, 0.0));
    assert_eq!(play.step(), [ran("in_a", id)]);
    walk(&mut play.world, creature, at(15.0, 5.0));
    assert_eq!(play.step(), [], "it is still there");
    walk(&mut play.world, creature, at(15.0, 10.1));
    assert_eq!(play.step(), [ran("out_a", id)]);
    let last = &play.world.objects.get(id).expect("it is there").last;
    assert_eq!((last.entering, last.exiting), (creature, creature));
}

#[test]
fn who_leaves_one_and_enters_another_leaves_first() {
    let mut play = Play::new(Game::K1);
    for (tag, west, east) in [("c", 0.0, 3.0), ("a", 0.0, 10.0), ("b", 10.0, 20.0), ("d", 12.0, 20.0)] {
        trigger(&mut play, tag, west, east);
    }
    let creature = play.creature("walker", -1.0);
    walk(&mut play.world, creature, at(1.0, 0.0));
    assert_eq!(heard(&mut play), ["in_c", "in_a"], "in the order in which they came to the area");
    walk(&mut play.world, creature, at(15.0, 0.0));
    assert_eq!(heard(&mut play), ["out_c", "out_a", "in_b", "in_d"]);
}

#[test]
fn running_across_counts_only_between_two_others() {
    let mut play = Play::new(Game::K1);
    let creature = play.creature("runner", 0.0);
    trigger(&mut play, "narrow", 5.0, 5.1);
    walk(&mut play.world, creature, at(6.0, 0.0));
    assert_eq!(heard(&mut play), Vec::<String>::new(), "from bare ground to bare ground");
    trigger(&mut play, "wide", 6.0, 9.0);
    walk(&mut play.world, creature, at(4.0, 0.0));
    assert_eq!(heard(&mut play), Vec::<String>::new());
    walk(&mut play.world, creature, at(7.0, 0.0));
    assert_eq!(heard(&mut play), ["in_wide", "in_narrow", "out_narrow"]);
    jump(&mut play.world, creature, at(4.0, 0.0));
    assert_eq!(heard(&mut play), ["out_wide"], "whoever jumps crosses nothing");
}

#[test]
fn who_cuts_a_corner_leaves_and_comes_back() {
    let mut play = Play::new(Game::K1);
    // A trigger in the form of a U that is open to the north.
    let corners = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (6.0, 9.0), (6.0, 3.0), (3.0, 3.0), (3.0, 9.0), (0.0, 9.0)];
    let id = play.ground(Kind::Trigger(Box::default()), "u", &corners);
    for (hook, name) in [(Hook::Enter, "in"), (Hook::Exit, "out")] {
        play.script(name, nothing());
        play.hook(id, hook, name);
    }
    let creature = play.creature("walker", -1.0);
    for (x, y, expected) in [(4.5, 5.0, &[][..]), (1.5, 5.0, &["in"]), (4.5, 1.5, &[]), (1.5, 5.0, &[])] {
        jump(&mut play.world, creature, at(x, y));
        assert_eq!(heard(&mut play), expected, "at {x}, {y}");
    }
    walk(&mut play.world, creature, at(7.5, 5.0));
    assert_eq!(heard(&mut play), ["out", "in"]);
}

#[test]
fn a_door_only_minds_the_leader() {
    let mut play = Play::new(Game::K1);
    let door = play.ground(Kind::Door(Box::default()), "door", &strip(10.0, 12.0));
    play.script("click", nothing());
    play.script("other", nothing());
    play.hook(door, Hook::Click, "click");
    play.hook(door, Hook::Enter, "other");
    play.hook(door, Hook::Exit, "other");
    let leader = play.player(0.0);
    let (follower, stranger) = (play.creature("follower", 0.0), play.creature("stranger", 0.0));
    play.world.party.join(follower);
    for creature in [follower, stranger] {
        walk(&mut play.world, creature, at(11.0, 0.0));
    }
    assert_eq!(play.step(), []);
    walk(&mut play.world, leader, at(11.0, 0.0));
    assert_eq!(play.step(), [ran("click", door)]);
    assert_eq!(play.world.objects.get(door).expect("it is there").last.entering, leader);
    walk(&mut play.world, leader, at(20.0, 0.0));
    assert_eq!(play.step(), []);
}

#[test]
fn a_trigger_that_is_gone_hears_nothing() {
    let mut play = Play::new(Game::K1);
    let id = trigger(&mut play, "a", 10.0, 20.0);
    let creature = play.creature("walker", 0.0);
    walk(&mut play.world, creature, at(15.0, 0.0));
    assert_eq!(heard(&mut play), ["in_a"]);
    area::leave(&mut play.world, id);
    assert_eq!(play.world.area.region(id), None);
    walk(&mut play.world, creature, at(16.0, 0.0));
    walk(&mut play.world, creature, at(25.0, 0.0));
    assert_eq!(heard(&mut play), ["out_a"], "it still exists and is told once");
}

#[test]
fn the_script_of_a_trigger_sees_who_came() {
    let mut play = Play::new(Game::K1);
    let id = play.ground(Kind::Trigger(Box::default()), "a", &strip(10.0, 20.0));
    let print = |action| Code::new().call(action).call(Action::PrintObject).end();
    play.script("in", print(Action::GetEnteringObject));
    play.script("out", print(Action::GetExitingObject));
    play.hook(id, Hook::Enter, "in");
    play.hook(id, Hook::Exit, "out");
    let creature = play.creature("walker", 0.0);
    for (x, place) in [(15.0, "in"), (0.0, "out")] {
        walk(&mut play.world, creature, at(x, 0.0));
        play.step();
        assert_eq!(play.output.printed, [format!("{:x}", creature.raw())], "{place}");
    }
}

#[test]
fn a_script_goes_through_all_who_are_on_the_ground_of_a_trigger() {
    const CREATURES: i32 = 1;
    const DOORS: i32 = 8;
    const ANYTHING: i32 = 0x7FFF;
    let mut play = Play::new(Game::K1);
    let id = trigger(&mut play, "a", 10.0, 20.0);
    for (tag, x) in [("west", 9.0), ("second", 15.0), ("first", 11.0), ("dead", 12.0), ("third", 19.0), ("east", 21.0)]
    {
        let creature = play.creature(tag, x);
        play.object(creature).hit_points = i32::from(tag != "dead");
    }
    play.place(Kind::Door(Box::default()), "door", 14.0);
    // Four names, one for each call.
    let mut names = |kind: i32, zone: i32| {
        let ask = |action: Action| {
            let code = Code::new().int(zone).int(kind).object(0).call(action);
            code.call(Action::GetTag).call(Action::PrintString)
        };
        let more = (0..3).fold(ask(Action::GetFirstInPersistentObject), |code, _| {
            code.with_call(ask(Action::GetNextInPersistentObject))
        });
        play.printed(id, more)
    };
    assert_eq!(names(CREATURES, 0), ["first", "second", "third", ""]);
    assert_eq!(names(DOORS, 0), ["door", "", "", ""]);
    assert_eq!(names(ANYTHING, 0), ["first", "door", "second", "third"]);
    assert_eq!(names(CREATURES | DOORS, 0), [""; 4], "only one kind at a time");
    assert_eq!(names(CREATURES, 1), [""; 4]);
}

#[test]
fn the_inside_of_a_region_is_what_the_original_takes_for_it() {
    let square = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
    let corners = |corners: &[(f32, f32)]| corners.iter().map(|(x, y)| at(*x, *y)).collect();
    let region = Region::new(ObjectId::INVALID, corners(&square));
    for (x, y, inside) in [(2.0, 2.0, true), (0.001, 3.999, true), (-0.1, 2.0, false), (2.0, 4.1, false)] {
        assert_eq!(region.contains(at(x, y)), inside, "{x}, {y}");
    }
    // Whether the corners go round one way or the other makes no difference.
    let turned: Vec<_> = square.into_iter().rev().collect();
    assert!(Region::new(ObjectId::INVALID, corners(&turned)).contains(at(1.0, 3.0)));
    // Straight below the top of a triangle the original finds nobody.
    let triangle = Region::new(ObjectId::INVALID, corners(&[(0.0, 0.0), (8.0, 0.0), (4.0, 6.0)]));
    assert_eq!([3.999, 4.0, 4.001].map(|x| triangle.contains(at(x, 1.0))), [true, false, true]);
}
