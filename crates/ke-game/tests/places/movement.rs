//! Walking to places, around others and into doors, and steering the leader.

use std::sync::Arc;

use crate::common::{Code, Play, nothing, ran, resref};
use ke_formats::{Game, ResId, ResType, TwoDa, WalkFace, Walkmesh};
use ke_frame::{ObjectId, StepInput};
use ke_game::door::Door;
use ke_game::event::{Event, What};
use ke_game::faction::Factions;
use ke_game::module::Passage;
use ke_game::movement::{self, Gait, Line, Obstacle, Search, Walk};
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
fn effects_make_somebody_faster_or_slower() {
    let way = |effect: Action| {
        let mut play = play();
        let runner = play.creature("runner", 0.0);
        let effect = Code::new().int(50).call(effect);
        let myself = Code::new().object(0);
        let code = Code::new().float(0.0).with_call(myself).with_call(effect).int(2);
        play.printed(runner, code.call(Action::ApplyEffectToObject));
        play.object(runner).tasks.push(Task::Walk(Walk::to(Vec3::X * 100.0).at(Gait::Run)));
        (0..120).for_each(|_| drop(play.step()));
        let halfway = position(&play, runner).x;
        (0..60).for_each(|_| drop(play.step()));
        position(&play, runner).x - halfway
    };
    let [fast, slow] = [Action::EffectMovementSpeedIncrease, Action::EffectMovementSpeedDecrease].map(way);
    assert!(
        (fast - 6.0).abs() < 0.01 && (slow - 2.0).abs() < 0.01,
        "one and a half and half of 4 metres: {fast}, {slow}"
    );
}

#[test]
fn a_creature_looks_for_a_way_around_others() {
    let mut play = play();
    play.player(-90.0);
    let creature = play.creature("creature", 0.0);
    let other = play.creature("other", 2.0);
    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 4.0)));
    let place = position(&play, other);
    let (_, nearest) = until_done(&mut play, creature, place);
    assert_eq!(position(&play, creature), Vec3::X * 4.0);
    assert!(nearest >= 1.0, "it kept its distance: {nearest}");
}

/// Before the party is in the area, a creature only tries the straight way. One that has to be there in time appears there.
#[test]
fn nobody_looks_for_a_way_around_while_nobody_watches() {
    let mut play = play();
    play.creature("other", 2.0);
    let goal = Vec3::X * 4.0;
    let end = |play: &mut Play, walk: Walk| {
        let creature = play.creature("creature", 0.0);
        play.object(creature).tasks.push(Task::Walk(walk));
        let (steps, _) = until_done(play, creature, goal);
        let end = position(play, creature);
        play.world.objects.set_position(creature, Vec3::Y * 50.0);
        (steps, end)
    };
    let (_, short) = end(&mut play, Walk::to(goal));
    assert!((0.5..1.0).contains(&short.x), "as far as it goes straight: {short:?}");
    let (steps, there) = end(&mut play, Walk::to(goal).searching(Search::AroundOrStay).for_at_most(30_000));
    assert_eq!(there, goal);
    assert!(steps <= 2, "at once: {steps}");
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

#[test]
fn what_the_script_for_a_blocked_way_tells_somebody_to_do_is_done() {
    let mut play = play();
    let table = b"2DA V2.0\n\nlabel hostile\n0 Player 0\n1 Hostile 100\n";
    play.world.factions = Factions::read(&TwoDa::read(table).expect("a table"));
    let (creature, enemy) = (play.creature("creature", 0.0), play.creature("enemy", 5.0));
    (play.object(creature).faction, play.object(enemy).faction) = (0, 1);
    let code = Code::new().call(Action::ClearAllActions);
    let told = Code::new().string("told").call(Action::PrintString);
    let code = code.with_call(Code::new().piece(told).call(Action::ActionDoCommand));
    play.script("k_def_pathfail01", code.end());
    play.world.objects.set_position(enemy, Vec3::new(5.0, 9.0, 0.0));
    play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 10.0)));
    play.step();
    play.world.objects.set_position(enemy, Vec3::X * 5.0);
    let printed: Vec<String> = (0..300)
        .flat_map(|_| {
            play.step();
            std::mem::take(&mut play.output.printed)
        })
        .collect();
    assert_eq!(printed, ["told"]);
    assert!(position(&play, creature).x < 4.1, "and the walk is over");
}

#[test]
fn a_walk_that_is_taken_away_stops_at_once() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    play.script("clear", Code::new().call(Action::ClearAllActions).end());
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

/// The object with a tag, for the next call of a script.
fn tagged(tag: &str) -> Code {
    Code::new().int(0).string(tag).call(Action::GetObjectByTag)
}

/// The place of the object with a tag.
fn place_of(tag: &str) -> Code {
    tagged(tag).call(Action::GetLocation)
}

#[test]
fn a_creature_that_goes_to_an_object_tries_again_until_it_is_near() {
    let mut play = play();
    let (creature, goal) = (play.creature("creature", 0.0), play.creature("goal", 6.0));
    let there = Code::new().string("there").call(Action::PrintString);
    let go = Code::new().float(1.0).int(1).with_call(tagged("goal")).call(Action::ActionMoveToObject);
    play.printed(creature, go.with_call(Code::new().piece(there).call(Action::ActionDoCommand)));
    let mut busy = 0;
    while play.output.printed.is_empty() {
        play.step();
        busy += 1;
        // It moves away for as long as the other one is on its way.
        if busy < 240 {
            let place = position(&play, goal);
            play.world.objects.set_position(goal, place + Vec3::X * 0.05);
        }
        assert!(busy < 1200, "it never gets there");
    }
    let distance = position(&play, goal).distance(position(&play, creature));
    assert!((1.0..=1.4).contains(&distance), "both spaces and 0.3 m: {distance}");
    assert!(position(&play, creature).x > 12.0);
}

#[test]
fn a_creature_jumps_beside_somebody_or_to_a_free_place() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    let (other, waypoint) =
        (play.creature("other", 20.0), play.place(Kind::Waypoint(Box::default()), "waypoint", 40.0));
    play.object(waypoint).orientation = Vec3::Y;
    play.object(creature).orientation = Vec3::NEG_X;
    let jump = |tag: &str| Code::new().int(1).with_call(tagged(tag)).call(Action::ActionJumpToObject);
    play.printed(creature, jump("other"));
    let distance = position(&play, creature).distance(position(&play, other));
    assert!((1.0..3.0).contains(&distance), "beside it: {distance}");
    assert_eq!(play.object(creature).orientation, Vec3::X, "it doesn't look at it");

    play.printed(creature, jump("waypoint"));
    assert_eq!(position(&play, creature), Vec3::X * 40.0);
    assert_eq!(play.object(creature).orientation, Vec3::Y);
}

/// The first of these actions waits for the tasks before it, the second doesn't.
#[test]
fn jumping_can_wait_or_not() {
    let after = |action: Action| {
        let mut play = play();
        let creature = play.creature("creature", 0.0);
        play.place(Kind::Waypoint(Box::default()), "waypoint", 40.0);
        play.object(creature).tasks.push(Task::Wait(500));
        play.printed(creature, place_of("waypoint").call(action));
        let at_once = position(&play, creature).x;
        (0..40).for_each(|_| drop(play.step()));
        (at_once, position(&play, creature).x)
    };
    assert_eq!(after(Action::ActionJumpToLocation), (0.0, 40.0));
    assert_eq!(after(Action::JumpToLocation), (40.0, 40.0));
}

#[test]
fn a_creature_gets_away_from_somebody_as_far_as_it_is_told() {
    let mut play = play();
    let (creature, threat) = (play.creature("creature", 2.0), play.creature("threat", 0.0));
    let flee = Code::new().float(10.0).int(1).with_call(tagged("threat")).call(Action::ActionMoveAwayFromObject);
    play.printed(creature, flee);
    let place = position(&play, threat);
    until_done(&mut play, creature, place);
    let distance = position(&play, creature).x;
    assert!(distance >= 10.0, "{distance}");
    assert!(position(&play, creature).y.abs() < 1e-4, "straight away from it");
}

#[test]
fn a_creature_strolls_around_the_place_where_it_was_told_to() {
    let mut play = play();
    let creature = play.creature("creature", 30.0);
    // Somebody of the party has to be in the area.
    play.player(0.0);
    play.printed(creature, Code::new().call(Action::ActionRandomWalk));
    let (mut way, mut last) = (0.0, position(&play, creature));
    for _ in 0..3600 {
        play.step();
        let place = position(&play, creature);
        way += place.distance(last);
        last = place;
        let offset = place - Vec3::X * 30.0;
        assert!(offset.x.abs() <= 7.01 && offset.y.abs() <= 7.01, "{place:?}");
    }
    assert!(way > 20.0, "it hardly moved in a minute: {way} m");
}

#[test]
fn scripts_can_ask_what_somebody_is_busy_with() {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    play.creature("goal", 20.0);
    let ask = || Code::new().object(0).call(Action::GetCurrentAction).call(Action::PrintInteger);
    assert_eq!(play.printed(creature, ask()), ["65534"], "nothing");
    let go = Code::new().float(1.0).int(0).with_call(tagged("goal")).call(Action::ActionMoveToObject);
    assert_eq!(play.printed(creature, go.with_call(ask())), ["0"], "going somewhere");
    play.object(creature).tasks.clear();
    play.object(creature).tasks.push(Task::Wait(1000));
    assert_eq!(play.printed(creature, ask()), ["36"], "waiting");
    play.object(creature).tasks.clear();
    play.object(creature).tasks.push(Task::FaceObject(creature));
    assert_eq!(play.printed(creature, ask()), ["65535"], "something that has no number");
}

/// Around the anchor, at an angle from where it looks.
#[test]
fn a_formation_has_a_place_for_everybody() {
    let mut play = play();
    play.table("formations", "2DA V2.0\n\nangle_0 distance_0\n0 0 0\n1 90 3\n");
    let (creature, anchor) = (play.creature("creature", 0.0), play.creature("anchor", 10.0));
    play.object(anchor).orientation = Vec3::Y;
    let form = Code::new().int(0).int(1).object(0).with_call(tagged("anchor")).call(Action::SetFormation);
    play.printed(creature, form);
    until_done(&mut play, creature, Vec3::ZERO);
    let place = position(&play, creature);
    assert!(place.distance(Vec3::X * 7.0) < 1e-4, "to the left of the anchor: {place:?}");
    assert!(play.object(creature).orientation.distance(Vec3::Y) < 1e-4);
}

#[test]
fn a_door_to_another_module_is_entered_when_it_is_open_and_opened_when_it_is_not() {
    let goes_through = |is_open: bool| {
        let mut play = play();
        let creature = play.creature("creature", 0.0);
        let door = door(&mut play, 6.0, 5.0);
        play.script("blocked", nothing());
        play.hook(creature, Hook::Blocked, "blocked");
        play.object(door).door_mut().expect("a door").passage = Some(Passage::default());
        if is_open {
            post(&mut play, door, What::Open);
            (0..70).for_each(|_| drop(play.step()));
        }
        play.object(creature).tasks.push(Task::Walk(Walk::to(Vec3::X * 6.0).toward(door)));
        let mut blocked = false;
        for _ in 0..400 {
            blocked |= play.step().contains(&ran("blocked", creature));
        }
        (blocked, play.object(creature).tasks.is_empty())
    };
    assert_eq!(goes_through(true), (false, true));
    assert!(goes_through(false).0, "it asks for the door to be opened");
}

/// Where a creature lands that the Force throws along the x axis from 0, when a door is 3 m behind it whose middle is
/// `beside` metres beside the way.
fn thrown_at_a_door(half: f32, beside: f32) -> Vec3 {
    let mut play = play();
    let creature = play.creature("creature", 0.0);
    let door = door(&mut play, -3.0, half);
    play.world.objects.set_position(door, Vec3::new(-3.0, beside, 0.0));
    let from = Code::new().int(0).float(0.0).float(4.0).float(0.0).float(0.0).call(Action::Location);
    let push = from.call(Action::EffectForcePushTargeted);
    let code = Code::new().float(0.1).object(0).with_call(push).int(1).call(Action::ApplyEffectToObject);
    play.printed(creature, code);
    (0..60).for_each(|_| drop(play.step()));
    position(&play, creature)
}

#[test]
fn who_is_thrown_against_a_corner_stops_before_he_is_on_it() {
    // The door ends 0.1 m from the middle of the way.
    let place = thrown_at_a_door(1.0, 1.1);
    assert!((place.x + 2.701).abs() < 1e-3 && place.y == 0.0, "its body is 0.3 m wide: {place:?}");
}

#[test]
fn who_is_thrown_against_a_wall_stops_on_his_way_and_not_at_the_end_of_the_wall() {
    let place = thrown_at_a_door(5.0, 1.0);
    assert!((place.x + 2.67).abs() < 1e-3 && place.y.abs() < 1e-3, "three centimetres before the wall: {place:?}");
}
