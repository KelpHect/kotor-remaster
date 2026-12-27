//! Companions that follow the leader.

use std::sync::Arc;

use crate::common::{Code, Play, resref};
use ke_formats::{Game, ResId, ResType, WalkFace, Walkmesh};
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::movement::{Line, Order, Target};
use ke_game::object::{Kind, Object};
use ke_game::task::Task;
use ke_game::{snapshot, step};
use ke_math::{Vec2, Vec3};
use ke_script::Action;

/// The leader at the zero point, looking along the x axis, and the two companions who follow him, where they stand when the
/// party arrives somewhere.
fn play() -> (Play, [ObjectId; 3]) {
    let mut play = Play::new(Game::K1);
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 5\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.4 0.5 1.8 50 5 1.5\n"));
    let rows: String = (0..15).map(|row| format!("{row} {}\n", if row == 14 { 3 } else { 9 })).collect();
    play.table("ranges", &format!("2DA V2.0\n\nprimaryrange\n{rows}"));
    let leader = play.player(0.0);
    let companions = [("first", -0.7, -1.5), ("second", 0.8, 1.5)].map(|(tag, x, y)| {
        let id = play.creature(tag, x);
        play.world.objects.set_position(id, Vec3::new(x, y, 0.0));
        play.world.party.join(id);
        id
    });
    for id in companions {
        play.object(id).tasks.push(Task::Move(Order::FollowLeader));
    }
    (play, [leader, companions[0], companions[1]])
}

fn position(play: &Play, id: ObjectId) -> Vec3 {
    play.world.objects.get(id).map(Object::position).expect("it is there")
}

/// Steers for some steps. The camera looks along the x axis. Calls `look` after each step.
fn steer(play: &mut Play, movement: Vec2, steps: u32, mut look: impl FnMut(&Play)) {
    let input = StepInput { movement, ..StepInput::default() };
    for _ in 0..steps {
        step(&mut play.world, &play.content, &input, &mut play.output);
        look(play);
    }
}

#[test]
fn companions_walk_behind_the_leader_one_on_each_side() {
    let (mut play, [leader, first, second]) = play();
    let mut fastest = 0.0_f32;
    let mut last = position(&play, first);
    steer(&mut play, Vec2::Y, 300, |play| {
        let place = position(play, first);
        fastest = fastest.max(place.distance(last) * 60.0);
        last = place;
    });
    let on_the_way = position(&play, leader).distance(position(&play, second));
    assert!(on_the_way < 11.0, "they keep up: {on_the_way}");
    assert!((4.0..=7.6).contains(&fastest), "at most half as fast again: {fastest}");
    steer(&mut play, Vec2::ZERO, 180, |_| ());
    let [leader, first, second] = [leader, first, second].map(|id| position(&play, id));
    assert!(leader.x > 20.0);
    assert!(first.y < -1.0 && second.y > 1.0, "{first:?} to the right, {second:?} to the left");
    for place in [first, second] {
        let distance = leader.distance(place);
        assert!((1.0..8.0).contains(&distance), "{distance} m away");
    }
    assert!(first.x > second.x, "the first is nearer");
}

#[test]
fn everything_blurs_with_the_speed_of_a_leader_who_runs_with_the_force() {
    let (mut play, [leader, ..]) = play();
    play.rows("visualeffects", "type_fd progfx_duration\n2004 D 1601\n2032 D 1405");
    let blur = |play: &Play| snapshot(&play.world, &play.content).blur;
    let show = |row| {
        let picture = Code::new().int(0).int(row).call(Action::EffectVisualEffect);
        let nobody_else = Code::new().int(0).string("player").call(Action::GetObjectByTag);
        Code::new().float(0.0).with_call(nobody_else).with_call(picture).int(2).call(Action::ApplyEffectToObject)
    };
    play.printed(leader, show(2032));
    assert_eq!(blur(&play), None, "a shield doesn't do it");
    play.printed(leader, show(2004));
    assert_eq!(blur(&play), Some(0.0), "he stands");
    steer(&mut play, Vec2::Y * 0.5, 60, |_| ());
    let slow = blur(&play).expect("he walks");
    steer(&mut play, Vec2::Y, 60, |_| ());
    assert!((0.1..0.6).contains(&slow), "{slow}");
    let fast = blur(&play).expect("he runs");
    assert!((0.749..=0.75).contains(&fast), "{fast}");
}

/// Two walls across the way with a gap of two metres between them: no room for anybody to walk beside the leader.
fn gap(play: &mut Play, x: f32) {
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor\n");
    let corner = |y: f32, z: f32| Vec3::new(0.0, y, z);
    let face = |vertices| WalkFace { vertices, surface: 0, normal: Vec3::X, distance: 0.0 };
    let wall = |near: f32, far: f32| [corner(near, 0.0), corner(far, 0.0), corner(far, 3.0), corner(near, 3.0)];
    let mesh = Walkmesh {
        in_area: false,
        position: Vec3::ZERO,
        use_points: [Vec3::ZERO; 2],
        vertices: wall(1.0, 30.0).into_iter().chain(wall(-30.0, -1.0)).collect(),
        faces: vec![face([0, 1, 2]), face([0, 2, 3]), face([4, 5, 6]), face([4, 6, 7])],
        neighbours: Vec::new(),
        boxes: Vec::new(),
        borders: Vec::new(),
    };
    play.content.insert(ResId::new(resref("dor0"), ResType::DWK), Arc::new(mesh));
    play.place(Kind::Door(Box::default()), "gap", x);
}

#[test]
fn companions_come_through_a_gap_one_after_the_other() {
    let (mut play, [leader, first, second]) = play();
    gap(&mut play, 15.0);
    steer(&mut play, Vec2::Y, 400, |play| {
        for id in [first, second] {
            let place = position(play, id);
            let is_in_the_wall = (place.x - 15.0).abs() < 0.19 && place.y.abs() > 0.81;
            assert!(!is_in_the_wall, "{place:?}");
        }
    });
    steer(&mut play, Vec2::ZERO, 180, |_| ());
    let places = [leader, first, second].map(|id| position(&play, id));
    assert!(places.iter().all(|place| place.x > 16.0), "all are through: {places:?}");
    assert!(places[1..].iter().all(|place| place.distance(places[0]) < 9.0), "{places:?}");
}

#[test]
fn companions_find_back_to_a_leader_who_has_jumped() {
    let (mut play, [leader, first, second]) = play();
    steer(&mut play, Vec2::Y, 120, |_| ());
    steer(&mut play, Vec2::ZERO, 60, |_| ());
    let to = Vec3::new(50.0, 30.0, 0.0);
    let jump = Order::Jump { to: Target::Place(to, Vec3::X), line: Line::Any };
    play.object(leader).tasks.push(Task::Move(jump));
    play.step();
    play.step();
    assert_eq!(position(&play, leader), to);
    let before = position(&play, first);
    steer(&mut play, Vec2::ZERO, 120, |_| ());
    assert!(position(&play, first).distance(before) < 0.5, "they don't move before he does");
    steer(&mut play, Vec2::Y, 60, |_| ());
    steer(&mut play, Vec2::ZERO, 900, |_| ());
    let place = position(&play, leader);
    for id in [first, second] {
        let distance = position(&play, id).distance(place);
        assert!(distance < 9.0, "{distance} m away");
    }
}

#[test]
fn companions_look_for_a_way_of_their_own_when_they_cannot_see_the_trail() {
    let (mut play, [leader, first, second]) = play();
    gap(&mut play, 15.0);
    let jump = Order::Jump { to: Target::Place(Vec3::new(25.0, 12.0, 0.0), Vec3::X), line: Line::Any };
    play.object(leader).tasks.push(Task::Move(jump));
    play.step();
    // He goes on for more than the seven metres after which their goal moves with him.
    steer(&mut play, Vec2::Y, 150, |_| ());
    steer(&mut play, Vec2::ZERO, 900, |play| {
        for id in [first, second] {
            let place = position(play, id);
            let is_in_the_wall = (place.x - 15.0).abs() < 0.19 && place.y.abs() > 0.81;
            assert!(!is_in_the_wall, "{place:?}");
        }
    });
    let place = position(&play, leader);
    assert!(place.x > 33.0, "{place:?}");
    for id in [first, second] {
        let distance = position(&play, id).distance(place);
        assert!(distance < 9.0, "{distance} m away");
    }
}

#[test]
fn a_creature_stays_near_whom_it_is_told_to_follow() {
    let (mut play, [leader, ..]) = play();
    let droid = play.creature("droid", -8.0);
    play.object(droid).tasks.push(Task::Move(Order::Follow { object: leader, range: 2.5 }));
    steer(&mut play, Vec2::Y, 180, |_| ());
    steer(&mut play, Vec2::ZERO, 240, |_| ());
    let distance = position(&play, droid).distance(position(&play, leader));
    assert!((0.5..=2.9).contains(&distance), "{distance} m away");
}

#[test]
fn companions_make_way_when_the_leader_comes_back() {
    let (mut play, [leader, first, second]) = play();
    steer(&mut play, Vec2::Y, 300, |_| ());
    // Straight back, through where they are.
    steer(&mut play, Vec2::NEG_Y, 300, |_| ());
    let x = position(&play, leader).x;
    assert!(x < 5.0, "nobody holds him up: {x}");
    steer(&mut play, Vec2::ZERO, 180, |_| ());
    for id in [first, second] {
        let distance = position(&play, id).distance(position(&play, leader));
        assert!(distance < 9.0, "{distance} m away");
    }
}

#[test]
fn who_stops_following_stays() {
    let (mut play, [_, first, second]) = play();
    steer(&mut play, Vec2::Y, 120, |_| ());
    play.object(first).tasks.clear();
    let place = position(&play, first);
    steer(&mut play, Vec2::Y, 240, |_| ());
    assert_eq!(position(&play, first), place);
    assert!(position(&play, second).x > place.x + 5.0, "the other goes on");
}

/// K1 0x00621210, 0x0063fe10.
#[test]
fn a_leader_whose_eyes_the_player_looks_with_turns_and_stays_where_it_is() {
    let (mut play, [leader, ..]) = play();
    let act = |play: &mut Play, commands: Vec<Command>, heading: f32| {
        let input = StepInput { movement: Vec2::Y, heading, commands, ..StepInput::default() };
        step(&mut play.world, &play.content, &input, &mut play.output);
        play.world.control.is_free_look()
    };
    assert!(act(&mut play, vec![Command::SetFreeLook(true)], 1.0));
    for _ in 0..60 {
        assert!(act(&mut play, vec![], 2.0));
    }
    assert_eq!(position(&play, leader), Vec3::ZERO);
    let facing = play.object(leader).orientation.truncate().to_angle();
    assert!((facing - 2.0).abs() < 1e-5, "{facing}");
    // A page of the menu ends it, and so does a second press of the key.
    assert!(!act(&mut play, vec![Command::ShowPage(Some(0))], 2.0));
    assert!(act(&mut play, vec![Command::SetFreeLook(true)], 2.0));
    assert!(!act(&mut play, vec![Command::SetFreeLook(false)], 2.0));
    for _ in 0..60 {
        act(&mut play, vec![], 2.0);
    }
    assert!(position(&play, leader).length() > 1.0, "it walks again");
    // Nobody looks around who has something to do.
    play.object(leader).tasks.push(Task::Move(Order::Follow { object: leader, range: 2.5 }));
    let input = StepInput { commands: vec![Command::SetFreeLook(true)], ..StepInput::default() };
    step(&mut play.world, &play.content, &input, &mut play.output);
    assert!(!play.world.control.is_free_look());
}
