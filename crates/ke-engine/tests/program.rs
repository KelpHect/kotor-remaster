//! Starts the built program the way a player's PC does.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use ke_formats::Game;
use ke_reflect::json::AnyJson;
use ke_tools::{Engine, Request, Response};
use made_up::Folder;

#[path = "../src/made_up.rs"]
mod made_up;

const PROGRAM: &str = env!("CARGO_BIN_EXE_ke-engine");

/// Runs the program without a game.
fn run(program: &Path, data: &Folder, options: &[&str]) -> Output {
    let mut command = Command::new(program);
    command.args(options).arg("--install").arg(&data.0).env("LOCALAPPDATA", &data.0);
    command.output().expect("the program starts")
}

#[test]
fn it_draws_the_asked_frames_and_leaves_a_log() {
    let data = Folder::new("log");
    let program = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let output = run(program, &data, &["--software", "--hidden", "--validate", "--frames", "20"]);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{console}");
    let log = fs::read_to_string(data.0.join("kotor-remaster/engine.log")).expect("a log file");
    assert!(log.contains("20 frames: "), "{log}");
    assert_eq!(console.replace('\r', ""), log.replace('\r', ""), "the console shows the same");
}

/// Every player has the same Direct3D, wherever the game is installed: the one that came with it, never that of Windows.
#[test]
fn it_runs_with_its_own_direct3d_or_not_at_all() {
    let data = Folder::new("runtime ü 漢字");
    let built = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let program = data.0.join("ke-engine.exe");
    fs::copy(built, &program).expect("room for a copy");
    fs::create_dir(data.0.join("D3D12")).expect("a new folder");
    for file in ["D3D12Core.dll", "d3d10warp.dll"] {
        let file = Path::new("D3D12").join(file);
        fs::copy(built.with_file_name(&file), data.0.join(&file)).expect("the build puts it beside the program");
    }
    let options = ["--software", "--hidden", "--frames", "1"];
    let output = run(&program, &data, &options);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));

    fs::remove_file(data.0.join("D3D12/D3D12Core.dll")).expect("the program has ended");
    let output = run(&program, &data, &options);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{console}");
    assert!(console.contains("is missing or damaged"), "{console}");
}

/// The text of the only crash record in the folder.
fn report(data: &Folder) -> String {
    let records: Vec<PathBuf> = fs::read_dir(data.0.join("kotor-remaster/crashes"))
        .expect("a folder for records")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_eq!(records.len(), 1, "{records:?}");
    fs::read_to_string(records[0].join("report.txt")).expect("a report")
}

#[test]
fn a_lost_device_ends_the_program_with_a_report() {
    let data = Folder::new("device");
    let program = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let output = run(program, &data, &["--software", "--hidden", "--frames", "5", "--fail", "device"]);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(70), "{console}");
    let report = report(&data);
    for fact in [
        "the graphics device was removed during",
        "DXGI_ERROR_DEVICE_REMOVED",
        "last GPU work",
        "video memory",
        "opened",
    ] {
        assert!(report.contains(fact), "no \"{fact}\" in:\n{report}");
    }
    assert!(console.contains("crash record: "), "{console}");
}

#[test]
fn a_panic_ends_the_program_with_a_report() {
    let data = Folder::new("panic");
    let program = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let output = run(program, &data, &["--software", "--hidden", "--frames", "5", "--fail", "panic"]);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(101), "{console}");
    let report = report(&data);
    for fact in [
        "the thread \"render\" panicked at",
        "asked for on the command line",
        "the device works",
        "render::provoke",
        "opened",
    ] {
        assert!(report.contains(fact), "no \"{fact}\" in:\n{report}");
    }
}

/// Gives a command and returns its answer.
fn ask(engine: &mut Engine, command: &str, arguments: &str) -> String {
    let arguments = AnyJson::new(arguments).expect("valid JSON");
    match engine.call(&Request { command: command.to_owned(), arguments, time_limit: 60.0 }) {
        Response::Answer(answer) => answer.to_string(),
        Response::Failure(failure) => panic!("{command}: {failure}"),
    }
}

/// Connects to a program that is just starting.
fn connect(label: &str) -> Engine {
    let started = Instant::now();
    loop {
        match Engine::connect(label) {
            Ok(engine) => return engine,
            Err(failure) => assert!(started.elapsed() < Duration::from_secs(30), "{failure}"),
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn it_answers_the_program_that_started_it_without_a_window() {
    let mut engine = Engine::start(OsStr::new(PROGRAM), &["--serve"]).expect("the program starts");
    let answer = ask(&mut engine, "version", "{}");
    assert!(answer.starts_with(r#"{"name": "ke-engine", "version": ""#), "{answer}");
    let world = ask(&mut engine, "read", r#"{"target": "world", "path": "objects.all"}"#);
    assert_eq!(world, r#"{"value": {}}"#, "no game is open");
}

/// A tool in the place of the player: it looks at the menu behind the window, takes its picture, and leaves.
#[test]
fn tools_reach_a_program_that_was_started_for_them() {
    let data = Folder::new("tools");
    let label = format!("window-{}", std::process::id());
    let mut command = Command::new(PROGRAM);
    command.args(["--software", "--hidden", "--skip-intro", "--silent", &format!("--tools={label}"), "--install"]);
    command.arg(data.with_game(Game::K1)).env("LOCALAPPDATA", &data.0);
    let mut program = command.stderr(Stdio::null()).spawn().expect("the program starts");
    let mut engine = connect(&label);
    let started = Instant::now();
    loop {
        let screens = ask(&mut engine, "screens", "{}");
        if screens.contains("mainmenu") {
            assert!(screens.contains("BTN_EXIT"), "{screens}");
            break;
        }
        // It takes a while on a machine that also builds.
        assert!(started.elapsed() < Duration::from_secs(120), "{screens}");
    }
    let picture = data.0.join("menu.png");
    ask(&mut engine, "window_picture", &format!(r#"{{"file": {picture:?}}}"#));
    assert!(fs::read(&picture).expect("the picture is there").starts_with(b"\x89PNG"));
    let press = AnyJson::new(r#"{"tag": "BTN_EXIT"}"#).expect("valid JSON");
    // The program may end before it answers.
    engine.call(&Request { command: "press".into(), arguments: press, time_limit: 60.0 });
    assert!(program.wait().expect("it can be waited for").success());
    assert!(Engine::connect(&label).is_err(), "it has gone");
}

#[test]
fn without_a_window_it_runs_until_somebody_says_quit() {
    let label = format!("quit-{}", std::process::id());
    let mut command = Command::new(PROGRAM);
    let mut program =
        command.args(["--serve", &format!("--tools={label}")]).stderr(Stdio::null()).spawn().expect("it starts");
    ask(&mut connect(&label), "version", "{}");
    ask(&mut connect(&label), "quit", "{}");
    assert!(program.wait().expect("it can be waited for").success());
}

/// The loop of an agent: open, look, change, go on, compare, take back.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_agent_changes_a_real_game_and_takes_it_back() {
    let folder = env::var("KOTOR_INSTALL").expect("KOTOR_INSTALL is set");
    let mut engine = Engine::start(OsStr::new(PROGRAM), &["--serve"]).expect("the program starts");
    let mut ask = |command: &str, arguments: &str| ask(&mut engine, command, arguments);
    ask("open", &format!(r#"{{"folder": {folder:?}, "module": "end_m01aa"}}"#));
    let five_seconds = r#"{"steps": 300}"#;
    let after = ask("advance", five_seconds);
    assert!(after.starts_with(r#"{"module": "end_m01aa", "steps": 300, "hash": "#), "{after}");

    let hit_points = r#""target": "world", "path": "objects.all[3].hit_points""#;
    let changed = ask("change", &format!(r#"{{{hit_points}, "value": 7}}"#));
    assert!(changed.starts_with(r#"{"Replaced": {"path": "objects.all[3].hit_points", "#), "{changed}");
    let other = ask("advance", five_seconds);
    for _ in 0..2 {
        ask("undo", "{}");
    }
    let straight = ask("advance", five_seconds);
    assert_ne!(straight, other, "the change made a difference");

    // Into another module and back. The files of the first one are needed again then.
    let there = r#"{"module": "end_m01ab", "waypoint": "", "movies": []}"#;
    ask("change", &format!(r#"{{"target": "world", "path": "destination", "value": {there}}}"#));
    let elsewhere = ask("advance", five_seconds);
    assert!(elsewhere.starts_with(r#"{"module": "end_m01ab", "steps": 300, "#), "{elsewhere}");

    // Back to the opened module, and the same ten seconds again: what was taken back is exactly as it was.
    for _ in 0..4 {
        ask("undo", "{}");
    }
    assert_eq!(ask("advance", five_seconds), after);
    assert_eq!(ask("advance", five_seconds), straight);
}
