//! The program `ke` as people and scripts use it, with its small test engine.

use std::io::Write as _;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Runs `ke --engine test` and gives the exit code, standard output and standard error.
fn ke_with_input(arguments: &[&str], input: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ke"))
        .args(["--engine", "test"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ke starts");
    child.stdin.take().expect("it is a pipe").write_all(input.as_bytes()).expect("ke reads or ignores it");
    let output = child.wait_with_output().expect("ke ends");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
    (output.status.code().expect("an exit code"), text(&output.stdout), text(&output.stderr))
}

fn ke(arguments: &[&str]) -> (i32, String, String) {
    ke_with_input(arguments, "")
}

/// The answer to a call that succeeds.
fn answer(arguments: &[&str]) -> String {
    let (code, answer, error) = ke(arguments);
    assert_eq!((code, &*error), (0, ""), "{arguments:?}");
    answer
}

#[test]
fn it_lists_and_describes_commands() {
    let list = answer(&["describe"]);
    assert!(
        list.contains(r#"{"name": "water", "kind": "Command", "about": "Waters all plants, so that they grow."}"#),
        "{list}"
    );
    let water = answer(&["describe", "name=water"]);
    assert!(water.contains(r#""minimum": 1, "maximum": 2, "default": 1.5"#), "{water}");
}

#[test]
fn arguments_come_in_every_form() {
    assert_eq!(answer(&["echo", "text=5"]), r#"{"text": "5"}"#, "the command wants a text");
    assert_eq!(answer(&["echo", r#"{"text": "a \"b\""}"#]), r#"{"text": "a \"b\""}"#);
    assert_eq!(
        ke_with_input(&["echo", "-"], r#"{"text": "ção"}"#),
        (0, r#"{"text": "ção"}"#.to_owned(), String::new())
    );
    let changed = answer(&["change", "target=garden", "path=plants[1].state", "value=Green"]);
    assert_eq!(changed, r#"{"Replaced": {"path": "plants[1].state", "before": {"Ripe": 12}, "after": "Green"}}"#);
    let changed = answer(&["change", "garden", "water", "2.5"]);
    assert_eq!(changed, r#"{"Replaced": {"path": "water", "before": 5.0, "after": 2.5}}"#);
    let added = answer(&["change", "value={\"kind\": \"5\"}", "garden", "plants[2]"]);
    assert!(added.starts_with(r#"{"Added": {"path": "plants[2]", "after": {"kind": "5", "#), "{added}");
    assert_eq!(answer(&["describe", "water"]), answer(&["describe", "name=water"]));
}

#[test]
fn the_exit_code_says_what_went_wrong() {
    let failure = |arguments: &[&str]| {
        let (code, answer, error) = ke(arguments);
        assert_eq!(answer, "", "{arguments:?}");
        (code, error)
    };
    let (code, error) = failure(&["remove", "target=garden", "path=water"]);
    assert_eq!(code, 1);
    assert_eq!(
        error,
        r#"{"kind": "Refused", "message": "water: only an item of a list or an entry of a map can be removed"}"#
    );
    assert_eq!(failure(&["dance"]).0, 2);
    assert_eq!(failure(&["water", "factor=5"]).0, 2);
    assert_eq!(failure(&["water", "much"]).0, 2);
    assert_eq!(failure(&["water", "1.5", "2"]).0, 2);
    assert_eq!(failure(&["water", "{"]).0, 2);
    assert_eq!(failure(&["--time-limit", "never", "water"]).0, 2);
    assert_eq!(failure(&["--engine", "there-is-none.exe", "water"]).0, 3);
    let (code, error) = failure(&["crash"]);
    assert_eq!(code, 5);
    assert!(error.contains("ended with exit code 101") && error.contains("this crash was asked for"), "{error}");
}

#[test]
fn what_an_engine_prints_by_mistake_is_not_taken_for_an_answer() {
    let (code, answer, error) = ke(&["chatter"]);
    assert_eq!((code, &*answer), (5, ""));
    assert!(error.contains("something else than an answer") && error.contains("a forgotten line"), "{error}");
}

#[test]
fn every_call_ends_in_time() {
    let waited = answer(&["--time-limit", "0.2", "wait", "seconds=50"]);
    assert!(waited.ends_with(r#""out_of_time": true}"#), "{waited}");
    let start = Instant::now();
    let (code, _, error) = ke(&["--time-limit", "0.2", "hang", "seconds=50"]);
    assert_eq!(code, 4);
    assert!(error.contains("no answer to the call within 0.2 s, so the engine was stopped"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(20), "it took {:?}", start.elapsed());
}

#[test]
fn an_engine_that_hangs_ends_with_the_program_that_started_it() {
    let mut engine = Command::new(env!("CARGO_BIN_EXE_ke"))
        .arg("test-engine")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the engine starts");
    let mut input = engine.stdin.take().expect("it is a pipe");
    writeln!(input, r#"{{"command": "hang", "arguments": {{"seconds": 50}}}}"#).expect("the engine is listening");
    drop(input);
    let start = Instant::now();
    assert_eq!(engine.wait().expect("it can be waited for").code(), Some(1));
    assert!(start.elapsed() < Duration::from_secs(20), "it took {:?}", start.elapsed());
}

/// An engine that runs by itself, until the test ends.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.kill().and_then(|()| self.0.wait()).expect("it can be stopped");
    }
}

#[test]
fn a_running_engine_keeps_its_state_between_calls() {
    let label = format!("test-{}", std::process::id());
    let running = Command::new(env!("CARGO_BIN_EXE_ke")).args(["test-engine", &label]).spawn().expect("it starts");
    let _running = Running(running);
    let option = format!("--running={label}");
    let start = Instant::now();
    while ke(&[&option, "echo", "text=there?"]).0 != 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "nobody answers");
    }
    let water = || answer(&[&option, "read", "target=garden", "path=water"]);
    assert_eq!(water(), r#"{"value": 5.0}"#);
    answer(&[&option, "water"]);
    assert_eq!(water(), r#"{"value": 3.0}"#);
    answer(&[&option, "undo"]);
    assert_eq!(water(), r#"{"value": 5.0}"#);

    // It isn't stopped by a call that takes too long, and doesn't mind that nobody waits for the answer.
    let (code, _, error) = ke(&[&option, "--time-limit", "0.1", "hang", "seconds=3"]);
    assert_eq!((code, error.contains("may still be busy")), (4, true), "{error}");
    assert_eq!(water(), r#"{"value": 5.0}"#);
}

#[test]
fn without_a_running_engine_there_is_no_answer() {
    let (code, _, error) = ke(&["--running=nobody", "describe"]);
    assert_eq!((code, &*error), (3, r#"{"kind": "NoEngine", "message": "no engine is running with --tools=nobody"}"#));
}
