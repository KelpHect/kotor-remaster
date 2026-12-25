//! What scripts can put off, hand to others and ask for.

mod common;

use common::{Code, Play, ran, resref};
use ke_formats::Game;
use ke_frame::{Command, ObjectId, SoundEvent, StepInput};
use ke_game::{Global, World, step};
use ke_math::Vec3;
use ke_script::Action;

/// A command that runs a script now.
fn run(play: &mut Play, script: &str, object: ObjectId) {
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
fn scripts_know_which_page_of_the_menu_is_open() {
    let mut play = Play::new(Game::K1);
    for script in ["k_sup_guiopen", "k_pend_screenchg", "ask"] {
        play.script(script, Code::new().call(Action::GetSubScreenID).call(Action::PrintInteger).end());
    }
    let module = play.world.module.object;
    let (opened, changed) = (ran("k_sup_guiopen", module), ran("k_pend_screenchg", ObjectId::INVALID));
    assert_eq!(play.obey(Command::ShowPage(Some(2))), [opened, changed.clone()]);
    assert_eq!(play.output.printed, ["3", "3"]);
    assert_eq!(play.obey(Command::ShowPage(Some(2))), []);
    assert_eq!(play.obey(Command::ShowPage(Some(0))), [changed]);
    assert_eq!(play.obey(Command::ShowPage(None)), []);
    run(&mut play, "ask", module);
    assert_eq!(play.output.printed, ["0"]);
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
    assert_eq!(play.output.printed, ["other"], "tags are kept in small letters");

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
fn a_piece_that_asks_for_itself_again_runs_once_in_a_turn() {
    let mut play = Play::new(Game::K1);
    let again = Code::new().int(0).object(0).string("again").call(Action::ExecuteScript);
    let piece = Code::new().int(1).call(Action::PrintInteger).with_call(again);
    play.script("again", Code::new().piece(piece).call(Action::ActionDoCommand).end());
    let creature = play.player(0.0);
    run(&mut play, "again", creature);
    for _ in 0..3 {
        assert_eq!(play.output.printed, ["1"]);
        play.step();
    }
}

#[test]
fn a_missing_handler_ends_the_script_and_names_the_action() {
    let mut play = Play::new(Game::K1);
    let print = Code::new().int(1).call(Action::PrintInteger);
    play.script("unwritten", print.clone().call(Action::GetCheatCode).with_call(print).end());
    let creature = play.creature("creature", 0.0);
    run(&mut play, "unwritten", creature);
    assert_eq!(play.output.printed, ["1"]);
    let [error] = play.output.failed.as_slice() else { panic!("{:?}", play.output.failed) };
    assert_eq!(error.action, Some(Action::GetCheatCode));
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

/// Twenty creatures that roll dice, wait and send each other pieces of scripts.
fn busy(seed: u32) -> Play {
    let mut play = Play::new(Game::K1);
    play.world.random = World::new(seed).random;
    // The arguments are in the order of the stack: value, index, object.
    let roll = Code::new().int(6).call(Action::Random).int(3).object(0).call(Action::SetLocalNumber);
    let later =
        roll.clone().with_call(Code::new().call(Action::GetFirstPC).call(Action::GetTag).call(Action::PrintString));
    let wait = Code::new().float(0.7).call(Action::ActionWait).piece(later.clone()).call(Action::ActionDoCommand);
    play.script(
        "beat",
        Code::new().piece(later).float(1.3).call(Action::DelayCommand).with_call(wait).with_call(roll).end(),
    );
    for x in 0..20 {
        let creature = play.creature("creature", x as f32);
        play.hook(creature, ke_game::object::Hook::Heartbeat, "beat");
    }
    play.player(3.0);
    play
}

#[test]
fn a_restored_world_goes_on_like_the_one_it_came_from() {
    let mut play = busy(5);
    let mut other = busy(5);
    let mut most_waiting = 0;
    for number in 0..1200 {
        // Every 50 steps the second world goes through a file.
        if number % 50 == 0 {
            let file = other.world.store();
            other.world = World::restore(&file).expect("the file is whole");
            most_waiting = most_waiting.max(other.world.events.waiting().len());
        }
        assert_eq!(play.step(), other.step(), "step {number}");
        assert_eq!(play.world.hash(), other.world.hash(), "step {number}");
    }
    assert_eq!(play.world, other.world);
    assert!(most_waiting > 3, "pieces of scripts waited in the files: {most_waiting}");
}

#[test]
fn a_damaged_file_is_refused() {
    let file = busy(5).world.store();
    for length in [0, 1, file.len() / 2, file.len() - 1] {
        assert!(World::restore(&file[..length]).is_err(), "{length} bytes");
    }
    let mut changed = file.clone();
    changed[file.len() / 2] ^= 1;
    assert!(World::restore(&changed).is_err());
}

#[test]
fn the_same_start_gives_the_same_world_at_every_step() {
    let course = |seed: u32| {
        let mut play = busy(seed);
        (0..600).map(move |_| {
            play.step();
            play.world.hash()
        })
    };
    let first: Vec<u64> = course(5).collect();
    assert_eq!(first, course(5).collect::<Vec<_>>());
    assert_ne!(first, course(6).collect::<Vec<_>>(), "another seed gives another course");
    let different: std::collections::BTreeSet<_> = first.iter().collect();
    assert_eq!(different.len(), first.len(), "every step is another state");
}

#[test]
fn a_sound_waits_for_the_tasks_before_it() {
    let mut play = Play::new(Game::K1);
    let creature = play.creature("creature", 7.0);
    let code = Code::new().float(0.5).call(Action::ActionWait).string("c_drdastro_atk1").call(Action::PlaySound);
    play.printed(creature, code);
    let steps = (1..100).find(|_| {
        play.step();
        !play.output.sounds.is_empty()
    });
    assert_eq!(steps, Some(30));
    let [SoundEvent::Play(sound)] = play.output.sounds.as_slice() else { panic!("one sound") };
    assert_eq!((sound.name, sound.place), (resref("c_drdastro_atk1"), Some(Vec3::new(7.0, 0.0, 0.0))));
}
