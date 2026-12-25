//! Starts the built program the way a player's PC does.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use ke_reflect::json::AnyJson;
use ke_tools::{Engine, Request, Response};

/// An empty folder that is deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("ke-engine-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).expect("the folder for temporary files is writable");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(program: &Path, data: &Folder, options: &[&str]) -> Output {
    let mut command = Command::new(program);
    command.args(options).env("LOCALAPPDATA", &data.0).output().expect("the program starts")
}

#[test]
fn it_draws_the_asked_frames_and_leaves_a_log() {
    let data = Folder::new("log");
    let program = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let output = run(program, &data, &["--software", "--hidden", "--validate", "--frames", "20"]);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{console}");
    let log = fs::read_to_string(data.0.join("kotor-remaster/engine.log")).expect("a log file");
    assert!(log.contains("20 frames in"), "{log}");
    assert_eq!(console.replace('\r', ""), log.replace('\r', ""), "the console shows the same");
}

/// Every player has the same Direct3D: the program doesn't fall back to the one of Windows.
#[test]
fn it_refuses_to_run_without_its_own_direct3d() {
    let data = Folder::new("runtime");
    let built = Path::new(env!("CARGO_BIN_EXE_ke-engine"));
    let program = data.0.join("ke-engine.exe");
    fs::copy(built, &program).expect("room for a copy");
    fs::create_dir(data.0.join("D3D12")).expect("a new folder");
    let adapter = Path::new("D3D12").join("d3d10warp.dll");
    fs::copy(built.with_file_name(&adapter), data.0.join(&adapter))
        .expect("the software adapter lies beside the program");
    let output = run(&program, &data, &["--software", "--hidden", "--frames", "1"]);
    let console = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{console}");
    assert!(console.contains("CreateDeviceFactory"), "{console}");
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

/// Asks for the version and gives the answer as text.
fn version(engine: &mut Engine) -> String {
    let request = Request { command: "version".to_owned(), arguments: AnyJson::default(), time_limit: 20.0 };
    match engine.call(&request) {
        Response::Answer(answer) => answer.to_string(),
        Response::Failure(failure) => panic!("{failure}"),
    }
}

#[test]
fn it_answers_the_program_that_started_it_without_a_window() {
    let program = OsStr::new(env!("CARGO_BIN_EXE_ke-engine"));
    let mut engine = Engine::start(program, &["--serve"]).expect("the program starts");
    let answer = version(&mut engine);
    assert!(answer.starts_with(r#"{"name": "ke-engine", "version": ""#), "{answer}");
}

#[test]
fn tools_reach_a_program_that_was_started_for_them() {
    let data = Folder::new("tools");
    let label = format!("test-{}", std::process::id());
    let start = |options: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ke-engine"));
        command.args(["--software", "--hidden"]).args(options).env("LOCALAPPDATA", &data.0).stderr(Stdio::null());
        command.spawn().expect("the program starts")
    };
    let mut program = start(&[&format!("--tools={label}")]);
    let started = Instant::now();
    let mut engine = loop {
        match Engine::connect(&label) {
            Ok(engine) => break engine,
            Err(failure) => assert!(started.elapsed() < Duration::from_secs(30), "{failure}"),
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert!(version(&mut engine).contains("ke-engine"));
    program.kill().and_then(|()| program.wait()).expect("it can be stopped");
    assert!(Engine::connect(&label).is_err(), "it has gone");
}
