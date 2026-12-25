//! The program `ke` as people and scripts use it, with its small test engine.

use std::io::Write as _;
use std::process::{Command, Stdio};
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
fn arguments_come_in_three_forms() {
    assert_eq!(answer(&["echo", "text=5"]), r#"{"text": "5"}"#, "the command wants a text");
    assert_eq!(answer(&["echo", r#"{"text": "a \"b\""}"#]), r#"{"text": "a \"b\""}"#);
    assert_eq!(
        ke_with_input(&["echo", "-"], r#"{"text": "ção"}"#),
        (0, r#"{"text": "ção"}"#.to_owned(), String::new())
    );
    let changed = answer(&["change", "target=garden", "path=plants[1].state", "value=Green"]);
    assert_eq!(changed, r#"{"path": "plants[1].state", "before": {"Ripe": 12}, "after": "Green"}"#);
    let changed = answer(&["change", "target=garden", "path=water", "value=2.5"]);
    assert_eq!(changed, r#"{"path": "water", "before": 5.0, "after": 2.5}"#);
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
    assert_eq!(failure(&["water", "factor"]).0, 2);
    assert_eq!(failure(&["water", "{"]).0, 2);
    assert_eq!(failure(&["--time-limit", "never", "water"]).0, 2);
    assert_eq!(failure(&["--engine", "there-is-none.exe", "water"]).0, 3);
    let (code, error) = failure(&["crash"]);
    assert_eq!(code, 5);
    assert!(error.contains("ended with exit code 101") && error.contains("this crash was asked for"), "{error}");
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
