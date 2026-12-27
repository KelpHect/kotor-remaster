//! Opening modules made in code, and going from one to another.

use crate::common::place::{arrive, play_with_player};
use crate::common::{Code, Play, resref, wall};
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Command, ObjectId, StepInput, Words};
use ke_game::animation::{self, Ambient, Animation};
use ke_game::area::Destination;
use ke_game::door::Door;
use ke_game::event::{Event, What};
use ke_game::module::Passage;
use ke_game::object::{Hook, Kind, Object, ObjectType};
use ke_game::trigger::{jump, walk};
use ke_game::{World, module, step, view};
use ke_math::{Vec2, Vec3};
use ke_script::Action;

fn x_of(play: &Play, id: ObjectId) -> f32 {
    play.world.objects.get(id).expect("it is there").position().x
}

#[test]
fn the_party_arrives_after_everybody_has_come_to_life() {
    let (mut play, player) = play_with_player();
    let entered = arrive(&mut play, &Destination::entry(resref("first")));
    assert_eq!(entered, ["guard", "player"]);
    assert_eq!(x_of(&play, player), 100.0, "the entry");
    let door = play.world.objects.of_type(ObjectType::Door).next().expect("a door");
    assert_eq!((door.hit_points, door.max_hit_points), (20, 20), "never more than when it is whole");
}

#[test]
fn a_script_leads_the_party_to_another_module() {
    let (mut play, player) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    let guard = play.world.objects.by_tag(b"guard")[0];

    let movies = (0..5).fold(Code::new(), |code, _| code.string("")).string("fly");
    play.printed(guard, movies.string("arrival").string("Second").call(Action::StartNewModule));
    let destination = play.world.destination.clone().expect("a script asked for it");
    assert_eq!((destination.module, destination.movies.as_slice()), (resref("second"), &[resref("fly")][..]));

    assert_eq!(arrive(&mut play, &destination), ["guard", "player"]);
    assert_eq!(x_of(&play, player), 50.0, "the waypoint, not the door");
    assert_eq!(play.world.objects.get(player).expect("it is there").orientation, Vec3::Y);
    assert!(!play.world.objects.contains(guard), "the first module is gone");
    assert_eq!((play.world.module.name, play.world.destination.clone()), (resref("second"), None));
}

#[test]
fn companions_forget_the_way_behind_their_leader_when_the_party_leaves() {
    let (mut play, player) = play_with_player();
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 5\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.4 0.5 1.8 50 5 1.5\n"));
    // The door at x = 30 is a wall across the way.
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor\n");
    play.content.insert(ResId::new(resref("dor0"), ResType::DWK), wall());
    arrive(&mut play, &Destination::entry(resref("first")));
    let friend = play.creature("friend", 98.0);
    play.script("follow", Code::new().call(Action::ActionFollowLeader).end());
    play.hook(friend, Hook::Spawn, "follow");
    for action in [Action::AddAvailableNPCByObject, Action::AddPartyMember] {
        play.printed(friend, Code::new().object(0).int(1).call(action));
    }
    let input = StepInput { movement: Vec2::Y, ..StepInput::default() };
    for _ in 0..90 {
        step(&mut play.world, &play.content, &input, &mut play.output);
    }
    assert!(x_of(&play, player) > 104.0, "there is a trail");
    // The wall is between the friend and the trail.
    play.world.objects.set_position(friend, Vec3::new(10.0, 0.0, 0.0));
    let to = Destination { waypoint: "arrival".into(), ..Destination::entry(resref("second")) };
    arrive(&mut play, &to);
    let friend = play.world.objects.by_tag(b"friend")[0];
    for _ in 0..240 {
        play.step();
        let away = (x_of(&play, friend) - x_of(&play, player)).abs();
        assert!(away < 5.0, "the friend is {away} m away");
    }
}

#[test]
fn a_command_leads_to_the_entry_when_the_waypoint_does_not_exist() {
    let (mut play, player) = play_with_player();
    let command = Command::GoToModule { module: resref("second"), waypoint: "nowhere".to_owned() };
    let input = StepInput { commands: vec![command], ..StepInput::default() };
    step(&mut play.world, &play.content, &input, &mut play.output);
    let destination = play.world.destination.clone().expect("a command asked for it");
    arrive(&mut play, &destination);
    assert_eq!(x_of(&play, player), 100.0);
}

#[test]
fn a_module_without_its_files_changes_nothing() {
    let (mut play, _) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    let before = play.world.clone();
    let empty = ke_game::Content::new(Game::K1);
    let result = module::open(&mut play.world, &empty, &Destination::entry(resref("second")));
    assert_eq!(result, Err(module::OpenError::NoModule));
    assert_eq!(play.world, before);
}

#[test]
fn nothing_happens_when_a_script_names_a_module_that_does_not_exist() {
    let (mut play, player) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    play.content.insert_module(resref("second"));
    let go = |name: &str| {
        let movies = (0..6).fold(Code::new(), |code, _| code.string(""));
        movies.string("").string(name).call(Action::StartNewModule)
    };
    assert_eq!(play.printed(player, go("third")), Vec::<String>::new(), "nobody hears that he leaves");
    assert_eq!(play.world.destination, None);
    assert_eq!(play.printed(player, go("second")), ["player"]);
    assert_eq!(play.world.destination, Some(Destination::entry(resref("second"))));
}

/// Makes steps until the party leaves, and gives back how many there were and what was printed.
fn until_the_party_leaves(play: &mut Play) -> (u32, Vec<String>) {
    let mut printed = Vec::new();
    for steps in 1..=60 {
        play.step();
        printed.append(&mut play.output.printed);
        if play.world.destination.is_some() {
            return (steps, printed);
        }
    }
    panic!("nobody leaves");
}

/// How much of the picture is hidden.
fn darkness(play: &Play) -> f32 {
    view(&play.world, &play.content, &play.output).fade.map_or(0.0, |fade| fade.opacity)
}

#[test]
fn it_is_dark_until_the_party_has_arrived_and_again_when_it_leaves() {
    let (mut play, player) = play_with_player();
    module::open(&mut play.world, &play.content, &Destination::entry(resref("first"))).expect("the module opens");
    while play.world.module.stage == module::Stage::Opening {
        assert_eq!(darkness(&play), 1.0);
        play.step();
    }
    let steps = (0..100).take_while(|_| (play.step(), darkness(&play) == 1.0).1).count();
    assert!((23..=25).contains(&steps), "half a second, counted from a tenth: {steps}");
    let steps = (0..100).take_while(|_| (play.step(), darkness(&play) > 0.0).1).count();
    assert!((58..=60).contains(&steps), "a second: {steps}");

    walk(&mut play.world, player, Vec3::X * 115.0);
    let (steps, _) = until_the_party_leaves(&mut play);
    assert_eq!((steps, darkness(&play)), (31, 1.0));
}

#[test]
fn the_picture_can_wait_for_a_conversation() {
    let (mut play, _) = play_with_player();
    play.script("hold", Code::new().call(Action::HoldWorldFadeInForDialog).end());
    module::open(&mut play.world, &play.content, &Destination::entry(resref("first"))).expect("the module opens");
    play.hook(play.world.module.object, Hook::PlayerEnter, "hold");
    (0..200).for_each(|_| drop(play.step()));
    assert_eq!(darkness(&play), 1.0);
    // The conversation that everybody waits for doesn't come.
    let module = play.world.module.object;
    play.printed(module, Code::new().call(Action::ResetDialogState));
    (0..30).for_each(|_| drop(play.step()));
    assert!((0.3..0.5).contains(&darkness(&play)), "{}", darkness(&play));
}

fn first_module() -> (Play, ObjectId) {
    let (mut play, player) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    (play, player)
}

#[test]
fn walking_into_a_way_out_leads_to_the_next_module_half_a_second_later() {
    let (mut play, player) = first_module();
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert!(play.world.area.crossing.is_some() && play.world.destination.is_none(), "the picture turns dark");
    let (steps, printed) = until_the_party_leaves(&mut play);
    assert_eq!((steps, printed.as_slice()), (30, &["player".to_owned()][..]), "the area hears of it");
    let destination = play.world.destination.clone().expect("somewhere to go");
    assert_eq!((destination.module, destination.waypoint), (resref("second"), "arrival".into()));
    play.step();
    assert_eq!(play.output.printed, Vec::<String>::new(), "only once");
}

/// What the player reads about the way out ahead, and whether the party can go.
fn way_out(play: &Play) -> Option<(Words, bool)> {
    let way = view(&play.world, &play.content, &play.output).playing.way_out?;
    Some((way.name, way.is_open))
}

#[test]
fn the_player_reads_where_the_way_out_ahead_leads() {
    let (mut play, player) = first_module();
    let way = play.world.objects.by_tag(b"way")[0];
    let trigger = play.object(way).trigger_mut().expect("a trigger");
    trigger.passage.as_mut().expect("it leads somewhere").name = Words::Number(5);
    // It begins at x = 110.
    for (x, ahead, found) in [
        (101.0, Vec3::X, None),
        (102.0, Vec3::X, Some((Words::Number(5), true))),
        (109.0, Vec3::X, Some((Words::Number(5), true))),
        (109.0, -Vec3::X, None),
    ] {
        jump(&mut play.world, player, Vec3::X * x);
        play.object(player).orientation = ahead;
        assert_eq!(way_out(&play), found, "from {x} to {ahead:?}");
    }
    play.object(player).orientation = Vec3::X;
    let companion = play.creature("companion", 70.0);
    play.world.party.join(companion);
    assert_eq!(way_out(&play), Some((Words::Number(5), false)), "somebody is too far away");
}

#[test]
fn a_door_is_a_way_out_ahead_while_it_is_open() {
    let mut play = Play::new(Game::K1);
    let player = play.player(0.0);
    play.object(player).orientation = Vec3::X;
    let mut way = |x: f32, name: u32| {
        let passage = Passage { module: resref("second"), name: Words::Number(name), ..Passage::default() };
        let mut door = Box::<Door>::default();
        door.passage = Some(passage);
        play.ground(Kind::Door(door), "door", &[(x, -1.0), (x + 1.0, -1.0), (x + 1.0, 1.0), (x, 1.0)])
    };
    let (far, near) = (way(6.0, 6), way(3.0, 3));
    assert_eq!(way_out(&play), None);
    for (door, name) in [(far, 6), (near, 3)] {
        let due = play.world.clock.now();
        play.world.events.post(Event { due, caller: player, target: door, what: What::Open });
        play.step();
        assert_eq!(way_out(&play), Some((Words::Number(name), true)), "the nearest one that is open");
    }
}

#[test]
fn only_the_leader_takes_the_party_away_and_only_all_of_it() {
    let (mut play, player) = first_module();
    play.script("k_trg_transfail", Code::new().string("gather").call(Action::PrintString).end());
    let companion = play.creature("companion", 100.0);
    play.world.party.join(companion);
    walk(&mut play.world, companion, Vec3::X * 115.0);
    play.step();
    assert_eq!(play.world.area.crossing, None, "a companion takes nobody with it");

    walk(&mut play.world, companion, Vec3::X * 80.0);
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert_eq!((play.world.area.crossing, play.output.printed.as_slice()), (None, &["gather".to_owned()][..]));

    // Exactly 30 metres are near enough. The leader has to come back into the way out.
    walk(&mut play.world, companion, Vec3::X * 85.0);
    walk(&mut play.world, player, Vec3::X * 100.0);
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert!(play.world.area.crossing.is_some());
}

#[test]
fn nobody_leaves_when_the_leader_falls_on_the_way() {
    let (mut play, player) = first_module();
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    play.world.objects.get_mut(player).expect("it is there").hit_points = 0;
    for _ in 0..60 {
        play.step();
    }
    assert_eq!((play.world.area.crossing, play.world.destination.clone()), (None, None));
}

#[test]
fn a_target_is_found_in_the_module_only() {
    let (mut play, _) = first_module();
    let way = play.world.objects.by_tag(b"way")[0];
    let target = Code::new().object(0).call(Action::GetTransitionTarget).call(Action::PrintObject);
    let waypoint = play.world.objects.of_type(ObjectType::Waypoint).next().expect("a waypoint").id();
    assert_eq!(play.printed(way, target), [format!("{:x}", waypoint.raw())], "the waypoint, not the door");
}

/// Goes to a module and gives back who came in there.
fn go(play: &mut Play, name: &str) -> Vec<String> {
    let input = StepInput {
        commands: vec![Command::GoToModule { module: resref(name), waypoint: String::new() }],
        ..StepInput::default()
    };
    step(&mut play.world, &play.content, &input, &mut play.output);
    let destination = play.world.destination.clone().expect("the command asks for it");
    arrive(play, &destination)
}

fn guard(world: &World) -> &Object {
    world.objects.get(world.objects.by_tag(b"guard")[0]).expect("it is there")
}

#[test]
fn every_module_has_its_own_time_after_a_game_was_loaded() {
    let (mut play, _) = first_module();
    play.world.campaign.has_loaded = true;
    let print = |word| Code::new().string(word).call(Action::PrintString);
    play.script("beat", print("beat").end());
    let guard_id = guard(&play.world).id();
    play.printed(guard_id, Code::new().piece(print("late")).float(5.0).call(Action::DelayCommand));
    let before = play.world.clock.now();

    go(&mut play, "second");
    assert!(play.world.clock.now().millis() < 1000, "it begins at midnight");
    let way = play.world.objects.by_tag(b"way")[0];
    let guard_id = guard(&play.world).id();
    let mut beats = |id, seconds: std::ops::Range<u64>| {
        play.hook(id, Hook::Heartbeat, "beat");
        assert!((0..600).any(|_| !play.step().is_empty()), "{seconds:?}");
        play.hook(id, Hook::Heartbeat, "");
        assert!(seconds.contains(&(play.world.clock.now().millis() / 1000)), "{:?}", play.world.clock.now());
    };
    beats(way, 6..7);
    // Its first heartbeat only starts its clock.
    beats(guard_id, 6..9);

    assert!(!go(&mut play, "first").contains(&"late".to_owned()), "nothing is late");
    assert!(play.world.clock.now().since(before) < 1000, "the clock stood still there");
    assert!((0..300).any(|_| {
        play.step();
        play.output.printed == ["late"]
    }));
}

#[test]
fn a_module_is_as_the_party_left_it() {
    let (mut play, player) = first_module();
    play.script("spawn", Code::new().string("spawned").call(Action::PrintString).end());
    play.script("later", Code::new().string("later").call(Action::PrintString).end());
    let guard_id = guard(&play.world).id();
    play.hook(guard_id, Hook::Spawn, "spawn");
    play.hook(player, Hook::Spawn, "spawn");
    let door = play.world.objects.of_type(ObjectType::Door).next().expect("a door").id();
    let delayed = Code::new().piece(Code::new().string("late").call(Action::PrintString)).float(5.0);
    play.printed(guard_id, delayed.call(Action::DelayCommand));
    walk(&mut play.world, guard_id, Vec3::X * 7.0);
    let guard_there = play.world.objects.get_mut(guard_id).expect("it is there");
    guard_there.hit_points = 3;
    guard_there.locals.set_number(2, 9);
    ke_game::area::leave(&mut play.world, door);
    play.world.objects.remove(door);
    let (module, area) = (play.world.module.object, play.world.area.object);
    let before = play.world.clock.now();

    assert_eq!(go(&mut play, "second"), ["guard", "spawned", "player"], "the player comes to life in every module");
    assert_ne!(guard(&play.world).id(), guard_id, "somebody else");
    assert_eq!(play.world.visits.modules.keys().copied().collect::<Vec<_>>(), [resref("first")]);
    for _ in 0..600 {
        play.step();
    }

    assert_eq!(go(&mut play, "first"), ["late", "spawned", "player"], "what was due meanwhile comes first");
    let guard_there = guard(&play.world);
    assert_eq!((guard_there.id(), guard_there.hit_points, guard_there.locals.number(2)), (guard_id, 3, 9));
    assert_eq!(guard_there.position(), Vec3::X * 7.0);
    assert_eq!(play.world.objects.of_type(ObjectType::Door).count(), 0, "what is gone stays away");
    assert_eq!((play.world.module.object, play.world.area.object), (module, area));
    assert!(play.world.clock.now().since(before) > 10_000, "the clock went on");
    let regions: Vec<_> = play.world.area.regions.iter().map(|region| region.object).collect();
    assert_eq!(regions, play.world.objects.by_tag(b"way"));
}

#[test]
fn bodies_start_anew_when_the_party_comes_back() {
    let (mut play, _) = first_module();
    let id = guard(&play.world).id();
    animation::set_ambient(&mut play.world, &play.content, id, Ambient::Paralyzed);
    play.step();
    let state = |play: &Play| (guard(&play.world).animation.now(), guard(&play.world).animation.wanted());
    assert_eq!(state(&play), (Animation::PARALYZED, Animation::PARALYZED));
    go(&mut play, "second");
    module::open(&mut play.world, &play.content, &Destination::entry(resref("first"))).expect("it is there");
    assert_eq!(state(&play), (Animation::PAUSE, Animation::PARALYZED));
}

#[test]
fn companions_come_in_without_the_area_hearing_of_it() {
    let (mut play, player) = first_module();
    let [companion, other] = ["companion", "other"].map(|tag| play.creature(tag, 100.0));
    let ask = |action: Action, number: i32| Code::new().object(0).int(number).call(action);
    let join = ask(Action::AddAvailableNPCByObject, 3).with_call(ask(Action::AddPartyMember, 3));
    play.printed(companion, join);
    play.printed(other, ask(Action::AddAvailableNPCByObject, 4).with_call(ask(Action::SetAvailableNPCId, 4)));
    play.world.objects.get_mut(companion).expect("it is there").locals.set_number(0, 5);

    assert_eq!(go(&mut play, "second"), ["guard", "player"]);
    let party = play.world.party.members().to_vec();
    assert!(party[0] == player && party.len() == 2 && party[1] != companion, "it is made anew");
    let object = play.world.objects.get(party[1]).expect("it is there");
    let beside = Vec3::new(99.3, -1.5, 0.0);
    assert_eq!((object.tag(), object.locals.number(0), object.position()), (&"companion".into(), 5, beside));
    assert!(play.world.objects.placed().contains(&party[1]) && !play.world.objects.contains(companion));

    assert_eq!(go(&mut play, "first"), ["player"]);
    assert!(play.world.objects.contains(other), "who only stood there stays with the area");
    assert_eq!(play.world.party.companions[4].object, ObjectId::INVALID, "and is no companion any more");
}

#[test]
fn the_game_forgets_modules_that_the_story_has_left_behind() {
    let (mut play, _) = play_with_player();
    let table = "2DA V2.0\n\nmodulename includeinsave savegroup deletesavegrouponenter\n\
        first first 1 1 ****\nsecond second 1 2 ****\nrace race 0 2 ****\nthird third 1 3 1\n";
    let table = TwoDa::read(table.as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref("modulesave"), ResType::TWO_DA), table);
    let mut visited = Vec::new();
    for name in ["first", "second", "race", "third", "unlisted", "first"] {
        go(&mut play, name);
        visited.push(play.world.visits.modules.keys().map(ToString::to_string).collect::<Vec<_>>().join(" "));
    }
    let expected = ["", "first", "first second", "second", "second third", "second third unlisted"];
    assert_eq!(visited, expected, "a race isn't kept, and the third module makes the game forget the first");
}
