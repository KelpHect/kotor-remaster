//! Sessions are repeated exactly, and where one isn't, the first step and the parts that differ are named.

mod common;

use common::{Code, Shelf, resref};
use ke_frame::{Command, StepInput};
use ke_game::{Global, Output, World};
use ke_play::{Recorder, Recording, Reload, make_step};
use ke_reflect::Deadline;

/// Two modules in which a guard counts his heartbeats.
fn modules() -> Shelf {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::count_beats(1));
    shelf.add("second", Code::count_beats(2));
    shelf
}

/// Plays some steps, with commands before some of them.
fn play(
    shelf: &mut Shelf,
    world: &mut World,
    recorder: &mut Recorder,
    steps: u32,
    command: impl Fn(u32) -> Option<Command>,
) {
    let mut output = Output::default();
    recorder.look(world);
    for step in 1..=steps {
        let input = StepInput { commands: command(step).into_iter().collect(), ..StepInput::default() };
        make_step(world, shelf, &input, &mut output).expect("the module is there");
        recorder.step(&input, world);
    }
}

fn go_to(module: &str) -> Command {
    Command::GoToModule { module: resref(module), waypoint: "arrival".to_owned() }
}

/// Forty seconds in the first module, then twenty in the second.
fn a_session(shelf: &mut Shelf) -> (World, Recording) {
    let mut world = shelf.begin("first");
    let mut recorder = Recorder::default();
    play(shelf, &mut world, &mut recorder, 3600, |step| (step == 2400).then(|| go_to("second")));
    assert_eq!(world.module.name, resref("second"));
    assert!(matches!(world.globals.get("beats"), Some(Global::Number(10..))), "{:?}", world.globals.get("beats"));
    let recording = recorder.recording(&world);
    (world, recording)
}

fn a_minute() -> Deadline {
    Deadline::after_seconds(60.0)
}

#[test]
fn a_session_repeats_at_every_step() {
    let mut shelf = modules();
    let (_, recording) = a_session(&mut shelf);
    let recording = Recording::restore(&recording.store()).expect("the file is whole");
    for reload in [Reload::Never, Reload::Every(1), Reload::Every(700)] {
        let replay = recording.play(&mut shelf, reload, a_minute()).expect("the modules are there");
        assert_eq!((replay.steps, replay.difference), (3600, None), "{reload:?}");
    }
}

#[test]
fn a_recording_takes_little_room() {
    let (_, recording) = a_session(&mut modules());
    // Four bytes for each step, three whole worlds and what came from outside.
    let size = recording.store().len();
    assert!(size < 3600 * 4 + 10_000, "{size} bytes");
}

#[test]
fn the_first_step_that_differs_is_named_with_its_parts() {
    let mut shelf = modules();
    let (_, recording) = a_session(&mut shelf);
    // The program changes: the guard of the second module counts faster.
    shelf.add("second", Code::count_beats(3));
    let replay = recording.play(&mut shelf, Reload::Never, a_minute()).expect("the modules are there");
    let difference = replay.difference.expect("he counts faster");
    assert_eq!((difference.module, difference.compared), (resref("second"), Some(3600)));
    assert!((2401..3000).contains(&difference.step), "his first heartbeat after step 2400, not {}", difference.step);
    let changes: Vec<&str> = difference.changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(changes, ["globals.values[beats].Number"]);
}

#[test]
fn a_world_that_a_tool_has_changed_is_part_of_the_recording() {
    let mut shelf = modules();
    let mut world = shelf.begin("first");
    let mut recorder = Recorder::default();
    play(&mut shelf, &mut world, &mut recorder, 100, |_| None);
    world.globals.set("beats", Global::Number(50));
    play(&mut shelf, &mut world, &mut recorder, 100, |_| None);
    let recording = recorder.recording(&world);
    let replay = recording.play(&mut shelf, Reload::Never, a_minute()).expect("the modules are there");
    assert_eq!((recording.steps(), replay.steps, replay.difference), (200, 200, None));
}

#[test]
fn a_replay_ends_with_its_time() {
    let mut shelf = modules();
    let (_, recording) = a_session(&mut shelf);
    let replay = recording.play(&mut shelf, Reload::Never, Deadline::after_seconds(0.0)).expect("nothing to open");
    assert_eq!((replay.steps, replay.difference), (0, None));
}

#[test]
fn a_damaged_recording_is_refused() {
    let (_, recording) = a_session(&mut modules());
    let mut file = recording.store();
    assert!(Recording::restore(&file[..file.len() / 2]).is_err());
    let middle = file.len() / 2;
    file[middle] ^= 1;
    assert!(Recording::restore(&file).is_err());
}
