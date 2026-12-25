//! What scripts can put off, hand to others and ask for.

mod common;

use common::{Code, Play, nothing, ran, resref};
use ke_formats::Game;
use ke_frame::{Command, StepInput};
use ke_game::{Global, World, step};
use ke_script::Action;

/// A command that runs a script now.
fn run(play: &mut Play, script: &str, object: ke_frame::ObjectId) {
    let commands = vec![Command::RunScript { script: resref(script), object }];
    step(&mut play.world, &play.content, &StepInput { commands, ..StepInput::default() }, &mut play.output);
}

#[test]
fn a_delayed_piece_runs_in_the_step_that_reaches_its_time() {
    let mut play = Play::new(Game::K1);
    let piece = Code::new().int(1).call(Action::PrintInteger);
    play.script("later", Code::new().piece(piece).float(0.5).call(Action::DelayCommand).end());
    let creature = play.creature("creature", 0.0);
    run(&mut play, "later", creature);
    let started = play.world.clock.now().millis();
    assert_eq!(play.until_something_runs(), (30, vec![ran("piece of later", creature)]));
    assert_eq!(play.world.clock.now().millis(), started + 500);
    assert_eq!(play.output.printed, ["1"]);
}

#[test]
fn delays_of_the_same_length_keep_their_order() {
    let mut play = Play::new(Game::K1);
    let later = |number: i32, seconds: f32| {
        Code::new().piece(Code::new().int(number).call(Action::PrintInteger)).float(seconds).call(Action::DelayCommand)
    };
    let script = later(3, 0.2).with_call(later(1, 0.1)).with_call(later(2, 0.1)).with_call(later(0, 0.0)).end();
    play.script("later", script);
    let creature = play.creature("creature", 0.0);
    run(&mut play, "later", creature);
    let mut printed = play.output.printed.clone();
    for _ in 0..20 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed, ["0", "1", "2", "3"]);
}

#[test]
fn a_piece_belongs_to_whom_it_is_assigned_and_dies_with_it() {
    let mut play = Play::new(Game::K1);
    let tag = Code::new().object(0).call(Action::GetTag).call(Action::PrintString);
    let assign = |target: &str| {
        let target = Code::new().int(0).string(target).call(Action::GetObjectByTag);
        Code::new().piece(tag.clone()).with_call(target).call(Action::AssignCommand)
    };
    play.script("assign", assign("other").with_call(assign("nobody")).end());
    let creature = play.creature("creature", 0.0);
    play.creature("Other", 0.0);
    run(&mut play, "assign", creature);
    assert_eq!(play.output.printed, ["Other"]);

    play.script("destroy", Code::new().piece(tag).float(0.1).call(Action::DelayCommand).end());
    run(&mut play, "destroy", creature);
    play.world.objects.remove(creature);
    for _ in 0..20 {
        assert_eq!(play.step(), []);
    }
}

#[test]
fn an_executed_script_runs_inside_and_leaves_its_number_behind() {
    let mut play = Play::new(Game::K1);
    play.script("inner", Code::new().call(Action::GetRunScriptVar).call(Action::PrintInteger).end());
    let execute = Code::new().int(1001).object(0).string("inner").call(Action::ExecuteScript);
    let print = Code::new().call(Action::GetRunScriptVar).call(Action::PrintInteger);
    play.script("outer", execute.with_call(print).end());
    let creature = play.creature("creature", 0.0);
    run(&mut play, "outer", creature);
    assert_eq!(play.output.printed, ["1001", "1001"]);
    run(&mut play, "inner", creature);
    assert_eq!(play.output.printed, ["1001"], "nothing resets it");
}

#[test]
fn tasks_follow_each_other_and_waiting_takes_its_time() {
    let mut play = Play::new(Game::K1);
    let say = |number: i32| {
        Code::new().piece(Code::new().int(number).call(Action::PrintInteger)).call(Action::ActionDoCommand)
    };
    let wait = Code::new().float(1.0).call(Action::ActionWait);
    play.script("tasks", say(1).with_call(say(2)).with_call(wait).with_call(say(3)).end());
    let creature = play.creature("creature", 0.0);
    run(&mut play, "tasks", creature);
    assert_eq!(play.output.printed, ["1", "2"]);
    let (steps, _) = play.until_something_runs();
    assert_eq!((steps, play.output.printed.clone()), (60, vec!["3".to_owned()]));

    play.script("clear", Code::new().call(Action::ClearAllActions).end());
    run(&mut play, "tasks", creature);
    run(&mut play, "clear", creature);
    assert!((0..100).all(|_| play.step().is_empty()));
}

#[test]
fn a_missing_handler_ends_the_script_and_names_the_action() {
    let mut play = Play::new(Game::K1);
    let print = Code::new().int(1).call(Action::PrintInteger);
    play.script("unwritten", print.clone().call(Action::SWMG_GetLastBulletHitDamage).with_call(print).end());
    let creature = play.creature("creature", 0.0);
    run(&mut play, "unwritten", creature);
    assert_eq!(play.output.printed, ["1"]);
    let [error] = play.output.failed.as_slice() else { panic!("{:?}", play.output.failed) };
    assert_eq!(error.action, Some(Action::SWMG_GetLastBulletHitDamage));
    assert_eq!(error.script, resref("unwritten"));
}

#[test]
fn a_command_changes_only_variables_that_exist() {
    let mut play = Play::new(Game::K1);
    play.world.globals.declare("K_KNOWN", Global::Number(0));
    let set = |name: &str| Command::SetGlobalNumber { name: name.to_owned(), value: 7 };
    let input = StepInput { commands: vec![set("k_known"), set("k_unknown")], ..StepInput::default() };
    step(&mut play.world, &play.content, &input, &mut play.output);
    assert_eq!(play.world.globals.iter().collect::<Vec<_>>(), [("k_known", &Global::Number(7))]);
}

#[test]
fn the_same_start_gives_the_same_world_at_every_step() {
    let play = |seed: u32| {
        let mut play = Play::new(Game::K1);
        play.world.random = World::new(seed).random;
        let roll = Code::new().int(6).call(Action::Random).int(3).object(0).call(Action::SetLocalNumber);
        // The arguments are in the order of the stack: value, index, object.
        play.script("roll", roll.end());
        play.script("quiet", nothing());
        for x in 0..20 {
            let creature = play.creature("creature", x as f32);
            play.hook(creature, ke_game::object::Hook::Heartbeat, "roll");
        }
        play.player(3.0);
        let worlds: Vec<World> = (0..600)
            .map(|_| {
                play.step();
                play.world.clone()
            })
            .collect();
        worlds
    };
    let first = play(5);
    assert!(first == play(5));
    assert!(first.last() != play(6).last(), "another seed gives another course");
}
