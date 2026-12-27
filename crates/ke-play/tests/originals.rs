//! Recordings of the original are compared with what the same scripts do in our engine.

mod common;

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread};

use common::{Code, Shelf, resref};
use ke_formats::Game;
use ke_play::{Comparison, Files, OriginalRecording, RunDifference, Runs};
use ke_script::{Action, signatures};

/// The heartbeat script of the guard: it reads the variable, and writes one more.
fn modules() -> Shelf {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::count_beats(1));
    shelf
}

fn number(action: Action) -> usize {
    signatures(Game::K1).iter().position(|signature| signature.action == action).expect("K1 has it")
}

/// The code of the guard's script, as his module has it.
fn code(shelf: &mut Shelf) -> Vec<u8> {
    shelf.content("first").script(resref("beat")).expect("it was added").code().to_vec()
}

/// Where a script calls its first and its second action.
fn places(code: &[u8]) -> [usize; 2] {
    let place = |action| {
        let call = [&[0x05, 0x00][..], &(number(action) as u16).to_be_bytes()].concat();
        code.windows(4).position(|bytes| bytes == call).expect("the script calls it")
    };
    BEAT.map(place)
}

const BEAT: [Action; 2] = [Action::GetGlobalNumber, Action::SetGlobalNumber];

/// The lines of a recording: the calls, then ten seconds in the module with these runs.
fn recording(calls: &[(Action, usize)], runs: &[&str]) -> String {
    let mut lines = vec![r#"{"kind":"header","payload":{"modules":["first"]}}"#.to_owned()];
    lines.extend(calls.iter().map(|(action, place)| {
        let action = number(*action);
        format!(
            r#"{{"kind":"kotor.action","payload":{{"action":{action},"at":{place},"args":["beats"],"answer":[]}}}}"#
        )
    }));
    lines.push(r#"{"kind":"kotor.module","ms":500,"module":"first","end":10500}"#.to_owned());
    lines.extend(runs.iter().map(|run| format!(r#"{{"kind":"kotor.run","ms":600,{run}}}"#)));
    lines.join("\n")
}

fn compare(shelf: &mut Shelf, text: &str) -> Comparison {
    let recording = OriginalRecording::read(text).expect("whole lines");
    recording.compare(shelf, Path::new("no saves"), 1, 1).expect("the module is there")
}

/// A guard asks for a flag that nobody has set. In the original it is set, and what comes next is left out.
fn flag_run(save: &str, is_set_later: bool) -> Comparison {
    let mut shelf = Shelf::default();
    let ask = Code::default().int(9).object(0).call(Action::GetLocalBoolean);
    shelf.add("first", ask.int(1).call(Action::Random));
    let code = code(&mut shelf);
    let place = |action| {
        let call = [&[0x05, 0x00][..], &(number(action) as u16).to_be_bytes()].concat();
        code.windows(4).position(|bytes| bytes == call).expect("the guard's script calls it")
    };
    let call = |action, place: usize, arguments: &str, answer: &str| {
        let action = number(action);
        format!(
            r#"{{"kind":"kotor.action","payload":{{"action":{action},"at":{place},"args":[{arguments}],"answer":[{answer}]}}}}"#
        )
    };
    let flag = r#"{"object":7},9"#;
    let mut lines = vec![
        format!(r#"{{"kind":"header","payload":{{"modules":["first"]{save}}}}}"#),
        call(Action::GetLocalBoolean, place(Action::GetLocalBoolean), flag, "512"),
        call(Action::SetLocalBoolean, 13, &format!("{flag},1"), ""),
        r#"{"kind":"kotor.module","ms":500,"module":"first","end":10500}"#.to_owned(),
        r#"{"kind":"kotor.run","ms":600,"object":7,"calls":[0]}"#.to_owned(),
    ];
    if is_set_later {
        lines.push(r#"{"kind":"kotor.run","ms":700,"object":7,"length":7,"calls":[1]}"#.to_owned());
    }
    compare(&mut shelf, &lines.join("\n"))
}

#[test]
fn a_flag_that_only_a_missing_save_can_have_set_explains_another_way() {
    let lost = r#","save":"lost""#;
    let of = |comparison: Comparison| (comparison.runs, comparison.same, comparison.by_chance, comparison.by_save);
    assert_eq!(of(flag_run(lost, false)), (1, 0, 0, 1));
    assert_eq!(of(flag_run("", false)), (1, 0, 0, 0), "a new campaign has nothing from before");
    assert_eq!(of(flag_run(lost, true)), (2, 0, 0, 0), "a script sets it, so ours has to do so too");
}

#[test]
fn what_needs_another_random_number_is_not_the_same_at_once() {
    let mut shelf = modules();
    let code = code(&mut shelf);
    let [get, set] = places(&code);
    let calls = [(BEAT[0], get), (BEAT[1], set)];
    let text = recording(&calls, &[r#""object":7,"calls":[0,1]"#, r#""object":7,"calls":[1,0]"#]);
    let recording = OriginalRecording::read(&text).expect("whole lines");
    // The second run has its like with no number, so ours plays as often as it may. That adds nothing to the first time.
    let mut play = |tries| recording.compare(&mut shelf, Path::new("no saves"), 1, tries).expect("the module is there");
    let (once, often) = (play(1), play(3));
    assert_eq!((often.runs, often.same, often.at_once), (2, 1, 1));
    assert_eq!(once.scripts[0].ours, often.scripts[0].ours, "only the first time counts");
}

#[test]
fn runs_that_call_the_same_actions_are_the_same() {
    let mut shelf = modules();
    let code = code(&mut shelf);
    let [get, set] = places(&code);
    let length = code.len();
    let calls = [(BEAT[0], get), (BEAT[1], set)];
    let whole = format!(r#""object":7,"length":{length},"calls":[0,1]"#);
    // The hook doesn't always tell the length, nor how a run ends.
    let runs = [&whole, r#""object":7,"calls":[0,1]"#, r#""object":7,"cut":true,"calls":[0]"#];
    let comparison = compare(&mut shelf, &recording(&calls, &runs));
    assert_eq!((comparison.module, comparison.runs, comparison.same), (resref("first"), 3, 3), "{comparison:?}");
    let [script] = &comparison.scripts[..] else { panic!("{:?}", comparison.scripts) };
    assert_eq!((script.script.as_str(), script.recorded, script.differences.len()), ("beat", 3, 0));
}

#[test]
fn runs_that_go_another_way_are_shown_with_what_came_before() {
    let mut shelf = modules();
    let code = code(&mut shelf);
    let [get, set] = places(&code);
    let calls = [(BEAT[0], get), (BEAT[1], set), (Action::Random, 3)];
    let ends = r#""object":7,"calls":[0]"#;
    let runs = [ends, ends, r#""calls":[0,1]"#, r#""object":7,"length":7,"calls":[2]"#];
    let comparison = compare(&mut shelf, &recording(&calls, &runs));
    assert_eq!((comparison.runs, comparison.same, comparison.by_chance), (4, 0, 0));
    let differences = |name: &str| {
        let script = comparison.scripts.iter().find(|script| script.script == name);
        script.map(|script| script.differences.clone()).unwrap_or_else(|| panic!("no {name}: {comparison:?}"))
    };
    let expected = RunDifference {
        runs: 2,
        same_actions: 1,
        original: "it ends".to_owned(),
        ours: "SetGlobalNumber".to_owned(),
        after_chance: false,
        after_save: false,
        original_before: vec![r#"GetGlobalNumber("beats")"#.to_owned()],
        ours_before: vec![r#"GetGlobalNumber("beats") = 1"#.to_owned()],
    };
    assert_eq!(differences("beat"), [expected]);
    // The guard's script isn't put off, and no script has 7 bytes.
    assert_eq!(differences("beat, a piece")[0].ours, "it never runs");
    assert_eq!(differences("a script of 7 bytes")[0].ours, "it never runs");
}

#[test]
fn the_player_stays_away_from_a_module_that_was_left_too_early() {
    let mut shelf = Shelf::default();
    shelf.add("before", Code::default());
    // The guard looks for the nearest character of a player.
    let look = [0, 0, -1, -1, -1, -1].into_iter().fold(Code::default(), |code, value| code.int(value));
    let look = look.int(1).object(0).int(1).int(1).call(Action::GetNearestCreature);
    shelf.add("first", look.int(1).call(Action::Random));
    let code = code(&mut shelf);
    let place = |action| {
        let call = [&[0x05, 0x00][..], &(number(action) as u16).to_be_bytes()].concat();
        code.windows(4).position(|bytes| bytes == call).expect("the script calls it")
    };
    let calls = [Action::GetNearestCreature, Action::Random].map(|action| (action, place(action)));
    let text = recording(&calls, &[r#""object":7,"calls":[0]"#]);
    let found = |shelf: &mut Shelf, more: &str| {
        let text = text.replacen(r#""modules""#, &format!(r#"{more}"before":[["before",1000]],"modules""#), 1);
        compare(shelf, &text).scripts[0].differences[0].ours_before.clone()
    };
    assert_ne!(found(&mut shelf, ""), found(&mut shelf, r#""absent":true,"#));
}

#[test]
fn a_missing_save_is_named() {
    let mut shelf = modules();
    let text = recording(&[], &[]).replacen(r#""modules""#, r#""save":"lost","modules""#, 1);
    assert_eq!(compare(&mut shelf, &text).missing_save.as_deref(), Some("lost"));
}

#[test]
fn broken_recordings_are_refused() {
    let text = recording(&[(BEAT[0], 21)], &[r#""object":7,"calls":[0]"#]);
    assert!(OriginalRecording::read(&text).is_ok());
    let without_head = text.lines().skip(1).collect::<Vec<_>>().join("\n");
    let without_module = text.lines().take(2).collect::<Vec<_>>().join("\n");
    let unknown_call = text.replace("[0]", "[1]");
    let too_early = text.replace(r#""ms":600"#, r#""ms":400"#);
    for broken in ["", &text[..text.len() / 2], &without_head, &without_module, &unknown_call, &too_early] {
        assert!(OriginalRecording::read(broken).is_err(), "{broken}");
    }
}

/// How many recorded runs go another way for no known reason. Lower it with every repair.
const OPEN: u32 = 11;

/// How many recorded runs ours is like when it plays every module once. Raise it with every repair: more tries hide a fault
/// that only makes a run rarer.
const AT_ONCE: u32 = 9796;

/// The recordings of the repository, each from the save that it began with, played at most `tries` times. `KOTOR_SAVES` is
/// the folder with these saves: `hideout`, `lower_city` and `temple_beach`. They were made with the original and aren't in
/// the repository.
fn compare_all(tries: u32) -> Runs {
    let folder = |name: &str| env::var(name).unwrap_or_else(|_| panic!("{name} names no folder"));
    let files = Files::open(folder("KOTOR_INSTALL")).and_then(Files::with_lengths).expect("a game");
    let saves = PathBuf::from(folder("KOTOR_SAVES"));
    let traces = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo runs the tests"))
        .join("../../engine/tests/fixtures/retail_traces");
    let mut recordings = Vec::new();
    for folder in [traces.join("live-modules"), traces] {
        for entry in fs::read_dir(folder).expect("a folder of the repository") {
            let path = entry.expect("it can be listed").path();
            if path.is_file() {
                let text = fs::read_to_string(&path).expect("it can be read");
                let recording = OriginalRecording::read(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"));
                recordings.push((text.len(), recording));
            }
        }
    }
    recordings.retain(|(_, recording)| recording.has_scripts());
    // The few long ones first: whoever began one of them last would keep all the others waiting.
    recordings.sort_by_key(|(length, _)| std::cmp::Reverse(*length));
    let next = AtomicUsize::new(0);
    let compare_some = || {
        let mut files = files.clone();
        let mut comparisons = Vec::new();
        while let Some((_, recording)) = recordings.get(next.fetch_add(1, Ordering::Relaxed)) {
            comparisons.push(recording.compare(&mut files, &saves, 0, tries).expect("every module opens"));
        }
        comparisons
    };
    // Half of the PC: other lanes build at the same time.
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get).div_ceil(2);
    let comparisons = thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(compare_some)).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("nothing panics")).collect::<Vec<_>>()
    });
    let mut runs = Runs::default();
    for comparison in comparisons {
        // Nobody has the save with which the recording of the Endar Spire began.
        if let Some(save) = comparison.missing_save.filter(|save| save != "endar_spire") {
            panic!("the save {save} isn't in KOTOR_SAVES");
        }
        runs.all += comparison.runs;
        runs.same += comparison.same;
        runs.at_once += comparison.at_once;
        runs.by_chance += comparison.by_chance;
        runs.by_save += comparison.by_save;
    }
    println!("{runs:?}, {} open", runs.open());
    runs
}

/// Every landing waits for this one, so it plays the recordings again only when the first time doesn't settle it.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR_SAVES"]
fn no_more_scripts_go_another_way_than_known() {
    let once = compare_all(1).at_once;
    if once < AT_ONCE {
        let open = compare_all(OriginalRecording::TRIES).open();
        assert!(
            open <= OPEN,
            "{open} runs go another way, {OPEN} are known; {once} are the same at once, {AT_ONCE} were"
        );
    }
}

/// Run this before you change `AT_ONCE` or `OPEN`: both have to be what it finds.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR_SAVES, and minutes"]
fn the_known_numbers_are_what_all_tries_find() {
    let runs = compare_all(OriginalRecording::TRIES);
    assert_eq!((runs.at_once, runs.open()), (AT_ONCE, OPEN));
}
