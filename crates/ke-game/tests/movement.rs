//! Walking to places, around others and into doors, and steering the leader.

mod common;

use std::sync::Arc;

use common::{Code, Play, nothing, ran, resref};
use ke_formats::{Game, ResId, ResType, WalkFace, Walkmesh};
use ke_frame::{ObjectId, StepInput};
use ke_game::door::Door;
use ke_game::event::{Event, What};
use ke_game::movement::{self, Gait, Line, Obstacle, Walk};
use ke_game::object::{Hook, Kind, Object};
use ke_game::step;
use ke_game::task::Task;
use ke_math::{Vec2, Vec3};
use ke_script::Action;

/// A game whose people are 0.3 m wide, keep half a metre from each other, walk 2 and run 4 metres a second, and are
/// steered at up to 5.
fn play() -> Play {
    let mut play = Play::new(Game::K1);
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 4\n1 NOMOVE 0 0\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5\n"));
    play
}

/// A mesh of one upright wall along the y axis, `half` metres to each side.
fn wall(half: f32) -> Arc<Walkmesh> {
    let face = |vertices| WalkFace { vertices, surface: 0, normal: Vec3::X, distance: 0.0 };
    let corner = |y: f32, z: f32| Vec3::new(0.0, y, z);
    Arc::new(Walkmesh {
        in_area: false,
        position: Vec3::ZERO,
        use_points: [Vec3::ZERO; 2],
        vertices: vec![corner(-half, 0.0), corner(half, 0.0), corner(half, 3.0), corner(-half, 3.0)],
        faces: vec![face([0, 1, 2]), face([0, 2, 3])],
        neighbours: Vec::new(),
        boxes: Vec::new(),
        borders: Vec::new(),
    })
}

/// A closed door across the x axis. When it is open, it stands 50 m to the side.
fn door(play: &mut Play, x: f32, half: f32) -> ObjectId {
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor\n");
    let aside = |y: f32| Arc::new(Walkmesh { position: Vec3::new(0.0, y, 0.0), ..Arc::unwrap_or_clone(wall(half)) });
    for (state, mesh) in [("dor0", wall(half)), ("dor1", aside(50.0)), ("dor2", aside(-50.0))] {
        play.content.insert(ResId::new(resref(state), ResType::DWK), mesh);
    }
    play.place(Kind::Door(Box::<Door>::default()), "door", x)
}

fn post(play: &mut Play, target: ObjectId, what: What) {
    let due = play.world.clock.now();
    play.world.events.post(Event { due, caller: target, target, what });
}

fn position(play: &Play, id: ObjectId) -> Vec3 {
    play.world.objects.get(id).map(Object::position).expect("it is there")
}

/// Makes steps until an object has nothing more to do, and gives back how many and how near it came to a place.
fn until_done(play: &mut Play, id: ObjectId, place: Vec3) -> (u32, f32) {
    let mut nearest = f32::INFINITY;
    for steps in 1..=3000 {
        play.step();
        nearest = nearest.min(position(play, id).distance(place));
        if play.object(id).tasks.is_empty() {
            return (steps, nearest);
        }
    }
    panic!("it is still busy after 50 seconds, at {:?}", position(play, id));
}

#[test]
fn a_creature_walks_to_a_place_and_goes_on_with_its_next_task() {
    let mut play = play();
    let (creature, goal) = (play.creature("creature", 0.0), play.place(Kind::Waypoint(Box::default()), "goal", 0.0));
    play.world.objects.set_position(goal, Vec3::new(3.0, 4.0, 0.0));
    let there = Code::new().string("there").call(Action::PrintString);
    let place = Code::new().int(0).int(0).string("goal").call(Action::GetObjectByTag).call(Action::GetLocation);
    let walk = place.call(Action::ActionMoveToLocation);
    let walk = walk.with_call(Code::new().piece(there).call(Action::ActionDoCommand));
    play.printed(creature, walk);

    (0..60).for_each(|_| drop(play.step()));
    let halfway = position(&play, creature);
    assert!((halfway.length() - 2.0).abs() < 0.05, "two metres in a second: {halfway:?}");
    let facing = play.object(creature).orientation;
    assert!(facing.distance(Vec3::new(0.6, 0.8, 0.0)) < 1e-4, "it looks where it goes: {facing:?}");
    assert!(play.output.printed.is_empty());
    let mut steps = 60;
    while play.output.printed.is_empty() {
        play.step();
        steps += 1;
    }
    assert_eq!(position(&play, creature), Vec3::new(3.0, 4.0, 0.0), "exactly there");
    assert!((150..200).contains(&steps), "2.5 seconds, and a bit more for slowing down: {steps}");
}

#[test]
fn a_creature_runs_twice_as_fast_and_stops_in_range() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    let walk = Walk::to(Vec3::X * 10.0).at(Gait::Run).within(3.0);
    play.object(creature).tasks.push(Task::Walk(walk));
    (0..61).for_each(|_| drop(play.step()));
    assert!((position(&play, creature).x - 4.0).abs() < 0.1);
    until_done(&mut play, creature, Vec3::ZERO);
    let x = position(&play, creature).x;
    assert!((7.0..7.01).contains(&x), "{x}");
}

#[test]
fn a_creature_looks_for_a_way_around_others() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    let other = play.creature("other", 2.0);
    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 4.0)));
    let place = position(&play, other);
    let (_, nearest) = until_done(&mut play, creature, place);
    assert_eq!(position(&play, creature), Vec3::X * 4.0);
    assert!(nearest >= 1.0, "it kept its distance: {nearest}");
}

/// The original only gets around a creature on the left of its way when it stands in the middle of a long straight part.
#[test]
fn somebody_who_steps_into_the_way_is_passed_on_one_side_only() {
    let ends = [0.2_f32, -0.2].map(|y| {
        let mut play = play();
        let (creature, other) = (play.creature("creature", 0.0), play.creature("other", 5.0));
        play.world.objects.set_position(other, Vec3::new(5.0, 9.0, 0.0));
        play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 10.0)));
        play.step();
        let place = Vec3::new(5.0, y, 0.0);
        play.world.objects.set_position(other, place);
        let (_, nearest) = until_done(&mut play, creature, place);
        assert!(nearest >= 1.0, "it kept its distance: {nearest}");
        position(&play, creature).x
    });
    assert_eq!(ends[0], 10.0, "around it");
    assert!(ends[1] < 4.1, "not around it: {ends:?}");
}

#[test]
fn a_door_that_shuts_before_a_creature_ends_its_walk_and_the_creature_hears_of_it() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    let door = door(&mut play, 6.0, 5.0);
    let who = Code::new().call(Action::GetBlockingDoor).call(Action::GetTag).call(Action::PrintString);
    play.script("blocked", who.end());
    play.hook(creature, Hook::Blocked, "blocked");
    post(&mut play, door, What::Open);
    (0..70).for_each(|_| drop(play.step()));

    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 10.0)));
    play.step();
    post(&mut play, door, What::Close);
    let (_, runs) = play.until_something_runs();
    assert_eq!(runs, [ran("blocked", creature)]);
    assert_eq!(play.output.printed, ["door"]);
    let x = position(&play, creature).x;
    assert!((5.6..=5.7).contains(&x), "its body touches the door: {x}");
    assert!(play.object(creature).tasks.is_empty());
}

#[test]
fn a_walk_to_a_creature_follows_it() {
    let mut play = play();
    let (creature, goal) = (play.creature("creature", 0.0), play.creature("goal", 6.0));
    let place = position(&play, goal);
    play.object(creature).tasks.push(Task::Walk(Walk::to(place).toward(goal).within(1.3)));
    (0..60).for_each(|_| drop(play.step()));
    play.world.objects.set_position(goal, Vec3::new(6.0, 8.0, 0.0));
    until_done(&mut play, creature, place);
    let distance = position(&play, creature).distance(Vec3::new(6.0, 8.0, 0.0));
    assert!((1.0..=1.4).contains(&distance), "beside it: {distance}");
}

#[test]
fn a_walk_that_takes_too_long_ends_with_a_jump() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    play.object(creature).creature_mut().expect("a creature").movement.speed = 1;
    let goal = Vec3::new(5.0, 5.0, 0.0);
    play.object(creature).tasks.push(Task::Walk(Walk::to(goal).for_at_most(2000)));
    (0..119).for_each(|_| drop(play.step()));
    assert_eq!(position(&play, creature), Vec3::ZERO, "it can't walk");
    until_done(&mut play, creature, goal);
    assert_eq!(position(&play, creature), goal);
}

#[test]
fn a_way_leads_around_others_and_names_the_door_that_shuts_it() {
    let mut play = play();
    let (creature, _) = (play.creature("creature", 0.0), play.creature("other", 2.0));
    let door = door(&mut play, 100.0, 40.0);
    let way = |play: &Play, x: f32| movement::way(&play.world, &play.content, creature, Vec3::ZERO, Vec3::X * x);
    let around = way(&play, 4.0).expect("there is one");
    assert_eq!(around.last(), Some(&(Vec3::X * 4.0)));
    assert!(around.len() > 1);
    play.world.objects.set_position(door, Vec3::X);
    assert_eq!(way(&play, 4.0), Err(Obstacle::Object(door)));
}

#[test]
fn a_safe_place_is_one_where_nobody_stands() {
    let mut play = play();
    let (creature, _) = (play.creature("creature", 0.0), play.creature("other", 5.0));
    let place = |play: &Play, reach: f32| {
        movement::safe_place(&play.world, &play.content, creature, Vec3::X * 5.0, reach, Line::Free)
    };
    let found = place(&play, 5.0).expect("there is one");
    let distance = found.distance(Vec3::X * 5.0);
    assert!((1.0..2.0).contains(&distance), "{found:?}");
    assert_eq!(place(&play, 1.0), None, "not so near");
    let free = movement::safe_place(&play.world, &play.content, creature, Vec3::X * 9.0, 5.0, Line::Any);
    assert_eq!(free, Some(Vec3::X * 9.0));
}

/// Steers for some steps. The camera looks along the x axis.
fn steer(play: &mut Play, movement: Vec2, steps: u32) {
    let input = StepInput { movement, ..StepInput::default() };
    (0..steps).for_each(|_| step(&mut play.world, &play.content, &input, &mut play.output));
}

#[test]
fn the_leader_goes_where_the_player_steers() {
    let mut play = play();
    let leader = play.player(0.0);
    steer(&mut play, Vec2::Y, 60);
    let ahead = position(&play, leader);
    // The way of a second at 5 m/s, less what it costs to gain speed.
    assert!((ahead.x - 4.5).abs() < 0.05 && ahead.y == 0.0, "{ahead:?}");
    steer(&mut play, Vec2::ZERO, 60);
    let still = position(&play, leader);
    assert!((0.1..0.6).contains(&(still.x - ahead.x)), "it comes to a stop: {still:?}");
    // To the right is -y when the camera looks along x. It turns within a moment.
    steer(&mut play, Vec2::X, 60);
    let right = position(&play, leader);
    assert!(right.y < -4.0 && right.x - still.x < 0.5, "{right:?}");
    let facing = play.object(leader).orientation;
    assert!(facing.distance(Vec3::NEG_Y) < 0.01, "{facing:?}");
}

#[test]
fn doors_and_people_stop_the_leader_and_he_slides_along_them() {
    let mut play = play();
    let leader = play.player(0.0);
    let door = door(&mut play, 3.0, 5.0);
    steer(&mut play, Vec2::Y, 120);
    let x = position(&play, leader).x;
    assert!((2.6..=2.7).contains(&x), "his body touches it: {x}");
    // The door stands askew now, and he comes along it.
    play.object(door).door_mut().expect("a door").bearing = 0.5;
    play.world.objects.set_position(leader, Vec3::ZERO);
    steer(&mut play, Vec2::Y, 60);
    let place = position(&play, leader);
    assert!(place.y < -0.5, "{place:?}");
    let from_the_door = (place - Vec3::X * 3.0).dot(Vec3::new(-(0.5_f32.cos()), -(0.5_f32.sin()), 0.0));
    assert!(from_the_door >= 0.29, "he is still in front of it: {from_the_door}");
}

#[test]
fn the_player_has_to_hold_on_to_take_the_leader_from_his_tasks() {
    let mut play = play();
    let leader = play.player(0.0);
    play.object(leader).tasks.push(Task::Wait(60_000));
    steer(&mut play, Vec2::Y, 17);
    assert_eq!((position(&play, leader).x, play.object(leader).tasks.is_empty()), (0.0, false));
    steer(&mut play, Vec2::Y, 20);
    assert!(position(&play, leader).x > 0.5 && play.object(leader).tasks.is_empty());
}

/// A script on somebody else's tasks changes nothing for a creature that is on its way.
#[test]
fn a_walk_that_is_taken_away_stops_at_once() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    play.script("clear", Code::new().call(Action::ClearAllActions).end());
    play.script("nothing", nothing());
    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 10.0)));
    (0..30).for_each(|_| drop(play.step()));
    play.run("clear", creature);
    let place = position(&play, creature);
    (0..30).for_each(|_| drop(play.step()));
    assert_eq!(position(&play, creature), place);
    // The same walk again begins anew.
    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 10.0)));
    until_done(&mut play, creature, Vec3::ZERO);
    assert_eq!(position(&play, creature), Vec3::X * 10.0);
}
