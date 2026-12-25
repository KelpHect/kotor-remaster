//! Recordings of the original are compared with what the same scripts do in our engine.

mod common;

use common::{Code, Shelf, resref};
use ke_formats::Game;
use ke_play::{OriginalRecording, RunDifference};
use ke_script::{Action, signatures};

/// The heartbeat script of the guard: it reads the variable, and writes it when it is still 0.
fn modules() -> Shelf {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::count_beats(1));
    shelf
}

fn number(action: Action) -> usize {
    signatures(Game::K1).iter().position(|signature| signature.action == action).expect("K1 has it")
}

/// The lines of a recording. A script is given by its length or as `None` when only the piece of work is known.
fn recording(runs: &[(Option<usize>, &[Action])]) -> String {
    let event = |kind: &str, payload: String| {
        format!(r#"{{"kind": "kotor.{kind}", "payload": {{{payload}}}, "seq": 1, "t_mono_ns": 5000000000}}"#)
    };
    let mut lines = vec![r#"{"kind": "header", "payload": {"modules": ["first"]}, "seq": 0}"#.to_owned()];
    for (length, actions) in runs {
        lines.push(event("command", r#""command": "0x12""#.to_owned()));
        lines.extend(length.map(|length| event("exec", format!(r#""length": {length}"#))));
        lines.extend(actions.iter().map(|action| event("action", format!(r#""action": {}"#, number(*action)))));
    }
    lines.join("\n")
}

/// The length of the guard's script, as his module has it.
fn length(shelf: &mut Shelf) -> usize {
    shelf.content("first").script(resref("beat")).expect("it was added").code().len()
}

const BEAT: [Action; 2] = [Action::GetGlobalNumber, Action::SetGlobalNumber];

#[test]
fn runs_that_call_the_same_actions_are_the_same() {
    let mut shelf = modules();
    let length = Some(length(&mut shelf));
    let text = recording(&[(length, &BEAT), (length, &BEAT), (None, &BEAT)]);
    // Nobody has a heartbeat before some seconds have passed, and a recording says how long it took.
    let text = text + "\n" + &recording(&[(None, &[])]).replace("5000000000", "15000000000");
    let recording = OriginalRecording::read(&text, None).expect("whole lines");
    assert_eq!((recording.module, recording.seconds), (resref("first"), 10.0));
    let comparison = recording.compare(&mut shelf).expect("the module is there");
    assert_eq!((comparison.runs, comparison.same), (3, 3), "{comparison:?}");
    let [script] = &comparison.scripts[..] else { panic!("{:?}", comparison.scripts) };
    assert_eq!((script.script.as_str(), script.recorded, script.difference.is_none()), ("beat", 3, true));
}

#[test]
fn a_run_that_goes_another_way_is_shown_with_what_came_before() {
    let mut shelf = modules();
    let length = Some(length(&mut shelf));
    let other = [Action::GetGlobalNumber, Action::Random, Action::PrintString];
    let text = recording(&[(length, &other), (Some(7), &[Action::Random])]).replacen("5000000000", "0", 1);
    let recording = OriginalRecording::read(&text, None).expect("whole lines");
    let comparison = recording.compare(&mut shelf).expect("the module is there");
    assert_eq!((comparison.runs, comparison.same), (2, 0));
    let difference = |name: &str| {
        let script = comparison.scripts.iter().find(|script| script.script == name);
        script.and_then(|script| script.difference.clone()).unwrap_or_else(|| panic!("{comparison:?}"))
    };
    let expected = RunDifference {
        same_actions: 1,
        after: vec!["GetGlobalNumber".to_owned()],
        original: "Random".to_owned(),
        ours: "SetGlobalNumber".to_owned(),
        after_chance: false,
    };
    assert_eq!(difference("beat"), expected);
    assert_eq!(difference("a script of 7 bytes").ours, "it never runs");
}

#[test]
fn broken_recordings_are_refused() {
    let text = recording(&[(Some(5), &BEAT)]);
    assert!(OriginalRecording::read(&text[..text.len() / 2], None).is_err(), "cut off");
    let without_head = text.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert!(OriginalRecording::read(&without_head, None).is_err());
    assert!(OriginalRecording::read(&without_head, Some(resref("first"))).is_ok());
}
