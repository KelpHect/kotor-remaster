//! The list of commands of an engine: what works for every part, and how changes are taken back.

use std::collections::BTreeMap;
use std::fs;

use ke_reflect::json::Json;
use ke_reflect::{CommandError, Deadline, Reflect, commands};
use ke_tools::{FailureKind, Tools};

/// The world of the tests.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct World {
    objects: BTreeMap<u32, Object>,
    log: Vec<String>,
    /// Made from the objects.
    #[reflect(rebuilt)]
    heaviest: u32,
}

/// A thing in the world.
///
/// It has more to it. This isn't in the list.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Object {
    #[reflect(unit = "kg", range = 1..=100)]
    weight: u32,
    parts: Vec<u8>,
}

/// How it is played.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Settings {
    #[reflect(range = 0.0..=1.0)]
    volume: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Engine {
    world: World,
    settings: Settings,
}

impl World {
    fn weigh(&mut self) {
        self.heaviest = self.objects.values().map(|object| object.weight).max().unwrap_or(0);
    }
}

/// How many objects there are.
#[derive(Reflect)]
struct Count {
    objects: u32,
}

#[commands]
impl World {
    /// Takes away every object lighter than this. Then it writes that down.
    fn sweep(&mut self, #[reflect(unit = "kg")] lighter_than: u32) -> Count {
        self.objects.retain(|_, object| object.weight >= lighter_than);
        self.log.push(format!("swept {lighter_than}"));
        self.weigh();
        Count { objects: self.objects.len() as u32 }
    }

    /// Changes something, and then gives up.
    fn stumble(&mut self) -> Result<(), CommandError> {
        self.log.push("oops".to_owned());
        Err("it was too dark".into())
    }

    /// Counts the objects.
    fn count(&self) -> Count {
        Count { objects: self.objects.len() as u32 }
    }
}

fn engine() -> Engine {
    let object = |weight, parts: &[u8]| Object { weight, parts: parts.to_vec() };
    let objects = BTreeMap::from([(1, object(5, &[1, 2, 3])), (2, object(50, &[])), (30, object(7, &[9]))]);
    let mut world = World { objects, log: Vec::new(), heaviest: 0 };
    world.weigh();
    Engine { world, settings: Settings { volume: 0.5 } }
}

fn tools() -> Tools<Engine> {
    Tools::new()
        .with_commands(|engine: &mut Engine| &mut engine.world)
        .with_target("world", |engine| &mut engine.world, World::weigh)
        .with_target("settings", |engine| &mut engine.settings, |_| {})
}

/// Gives a command and returns its answer, or the kind of failure and its message.
fn call(
    tools: &mut Tools<Engine>,
    engine: &mut Engine,
    name: &str,
    arguments: &str,
) -> Result<String, (FailureKind, String)> {
    let arguments = Json::parse(arguments).expect("valid JSON");
    let answer = tools.call(engine, name, &arguments, Deadline::after_seconds(5.0));
    answer.map(|answer| answer.to_string()).map_err(|failure| (failure.kind, failure.message))
}

#[test]
fn changes_of_every_kind_are_taken_back_and_repeated() {
    let (mut tools, mut engine) = (tools(), engine());
    let mut states = vec![engine.clone()];
    for (name, arguments) in [
        ("change", r#"{"target": "world", "path": "objects[1].weight", "value": 60}"#),
        ("change", r#"{"target": "settings", "path": "volume", "value": 0.25}"#),
        ("sweep", r#"{"lighter_than": 10}"#),
        ("change", r#"{"target": "world", "path": "objects[7]", "value": {"weight": 3, "parts": [4]}}"#),
        ("remove", r#"{"target": "world", "path": "objects[1].parts[0]"}"#),
    ] {
        call(&mut tools, &mut engine, name, arguments).expect(name);
        states.push(engine.clone());
    }
    assert_eq!(engine.world.heaviest, 60);
    assert_eq!(engine.world.objects.keys().copied().collect::<Vec<_>>(), [1, 2, 7]);
    assert_eq!(engine.world.objects[&1].parts, [2, 3]);

    for state in states.iter().rev().skip(1) {
        call(&mut tools, &mut engine, "undo", "{}").expect("there is something to take back");
        assert_eq!(engine, *state);
    }
    let nothing = call(&mut tools, &mut engine, "undo", "{}").expect_err("everything was taken back");
    assert_eq!(nothing, (FailureKind::Refused, "nothing was changed".to_owned()));
    for state in &states[1..] {
        call(&mut tools, &mut engine, "redo", "{}").expect("there is something to repeat");
        assert_eq!(engine, *state);
    }
    assert!(call(&mut tools, &mut engine, "redo", "{}").is_err());

    call(&mut tools, &mut engine, "undo", "{}").expect("the last one");
    call(&mut tools, &mut engine, "sweep", r#"{"lighter_than": 0}"#).expect("something new");
    let late = call(&mut tools, &mut engine, "redo", "{}").expect_err("something new came after it");
    assert_eq!(late.1, "nothing was taken back since the last change");
}

#[test]
fn a_step_that_does_not_fit_any_more_changes_nothing() {
    let (mut tools, mut engine) = (tools(), engine());
    call(&mut tools, &mut engine, "sweep", r#"{"lighter_than": 6}"#).expect("the first object goes");
    // The world goes on by itself between two commands, and now has another object with this number.
    engine.world.objects.insert(1, Object { weight: 99, parts: Vec::new() });
    let before = engine.clone();
    let (kind, message) = call(&mut tools, &mut engine, "undo", "{}").expect_err("the place is taken");
    assert_eq!(kind, FailureKind::Refused);
    assert!(
        message.starts_with("`sweep {\"lighter_than\": 6}` doesn't fit any more, because world has changed"),
        "{message}"
    );
    assert_eq!(engine, before);
    engine.world.objects.remove(&1);
    call(&mut tools, &mut engine, "undo", "{}").expect("the step was kept");
    assert_eq!(engine, self::engine());
}

#[test]
fn what_a_failed_command_did_can_be_taken_back() {
    let (mut tools, mut engine) = (tools(), engine());
    let failure = call(&mut tools, &mut engine, "stumble", "{}").expect_err("it gives up");
    assert_eq!(failure, (FailureKind::Refused, "it was too dark".to_owned()));
    assert_eq!(engine.world.log, ["oops"]);
    call(&mut tools, &mut engine, "undo", "{}").expect("it had changed something");
    assert_eq!(engine, self::engine());
}

#[test]
fn queries_and_refused_changes_leave_no_step() {
    let (mut tools, mut engine) = (tools(), engine());
    assert_eq!(call(&mut tools, &mut engine, "count", "{}").as_deref(), Ok(r#"{"objects": 3}"#));
    let refused = r#"{"target": "world", "path": "objects[1].weight", "value": 101}"#;
    let (_, message) = call(&mut tools, &mut engine, "change", refused).expect_err("too heavy");
    assert_eq!(message, "line 1: 101 isn't allowed; allowed are whole numbers, 1 to 100 kg");
    let same = r#"{"target": "world", "path": "objects[1].weight", "value": 5}"#;
    call(&mut tools, &mut engine, "change", same).expect("allowed");
    assert_eq!(call(&mut tools, &mut engine, "history", "{}").as_deref(), Ok(r#"{"steps": [], "next": null}"#));
    assert_eq!(engine, self::engine());
}

#[test]
fn the_history_names_commands_and_what_they_changed() {
    let (mut tools, mut engine) = (tools(), engine());
    call(&mut tools, &mut engine, "sweep", r#"{"lighter_than": 6}"#).expect("allowed");
    call(&mut tools, &mut engine, "change", r#"{"target": "settings", "path": "volume", "value": 1}"#)
        .expect("allowed");
    let history = call(&mut tools, &mut engine, "history", "{}").expect("a query");
    let history = Json::parse(&history).expect("valid JSON");
    let steps = history.get("steps").expect("a list").items();
    let changes = |step: &Json| {
        step.get("changes")
            .expect("a list")
            .items()
            .iter()
            .map(|line| line.as_text().expect("a text").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(changes(&steps[0]), ["volume: 0.5 -> 1.0"]);
    assert_eq!(
        changes(&steps[1]),
        [r#"objects[1]: removed {"weight": 5, "parts": [1, 2, 3]}"#, r#"log[0]: added "swept 6""#]
    );
    assert_eq!(steps[1].get("command").and_then(Json::as_text), Some(r#"sweep {"lighter_than": 6}"#));
}

#[test]
fn a_file_is_a_change_like_any_other() {
    let (mut tools, mut engine) = (tools(), engine());
    let file = std::env::temp_dir().join(format!("ke-tools-{}.json", std::process::id()));
    let arguments = format!(r#"{{"target": "world", "file": {:?}}}"#, file.display().to_string());
    call(&mut tools, &mut engine, "export", &arguments).expect("a writable folder");
    let text = fs::read_to_string(&file).expect("it was written");
    assert!(text.starts_with("{\n  \"$type\": \"World\",\n  \"$versions\": {\"World\": 1},\n"), "{text}");

    fs::write(&file, text.replace("\"weight\": 50", "\"weight\": 80")).expect("a writable file");
    let answer = call(&mut tools, &mut engine, "import", &arguments).expect("a valid file");
    assert!(answer.ends_with("\"changed\": 1}"), "{answer}");
    assert_eq!((engine.world.objects[&2].weight, engine.world.heaviest), (80, 80));
    call(&mut tools, &mut engine, "undo", "{}").expect("the file is a step");
    assert_eq!(engine, self::engine());

    fs::write(&file, text.replace("\"weight\": 50", "\"weight\": 500")).expect("a writable file");
    let (_, message) = call(&mut tools, &mut engine, "import", &arguments).expect_err("too heavy");
    let expected = "json, line 10: objects[2].weight: 500 isn't allowed; allowed are whole numbers, 1 to 100 kg";
    assert!(message.ends_with(expected), "{message}");
    assert_eq!(engine, self::engine());
    fs::remove_file(file).expect("it is still there");
}

#[test]
fn long_lists_come_in_pages() {
    let (mut tools, mut engine) = (tools(), engine());
    let mut names = Vec::new();
    let mut cursor = String::new();
    loop {
        let answer = call(&mut tools, &mut engine, "describe", &format!(r#"{{"limit": 4{cursor}}}"#)).expect("a query");
        let answer = Json::parse(&answer).expect("valid JSON");
        let list = answer.get("All").expect("everything is listed");
        let entries = list.get("entries").expect("a list").items();
        assert!((1..=4).contains(&entries.len()));
        names.extend(entries.iter().map(|entry| entry.get("name").and_then(Json::as_text).expect("a name").to_owned()));
        let Some(next) = list.get("next").and_then(Json::as_text) else { break };
        cursor = format!(r#", "cursor": "{next}""#);
    }
    let common = ["describe", "read", "parts", "change", "remove", "undo", "redo", "history", "export", "import"];
    assert_eq!(names, [&common[..], &["sweep", "stumble", "count", "world", "settings"]].concat());

    let parts = |tools: &mut Tools<Engine>, engine: &mut Engine, more: &str| {
        let arguments = format!(r#"{{"target": "world", "path": "objects", "limit": 2{more}}}"#);
        call(tools, engine, "parts", &arguments).expect("a query")
    };
    let first = parts(&mut tools, &mut engine, "");
    assert!(first.contains(r#""path": "objects[2]""#) && first.ends_with(r#""count": 3, "next": "2"}"#), "{first}");
    let rest = parts(&mut tools, &mut engine, r#", "cursor": "2""#);
    let expected =
        r#"{"parts": [{"path": "objects[30]", "value": "{\"weight\": 7, \"parts\": [9]}"}], "count": 3, "next": null}"#;
    assert_eq!(rest, expected);
}

#[test]
fn a_value_that_is_too_long_is_refused_with_a_way_on() {
    let (mut tools, mut engine) = (tools(), engine());
    let read = |tools: &mut Tools<Engine>, engine: &mut Engine, more: &str| {
        call(tools, engine, "read", &format!(r#"{{"target": "world", "path": "objects"{more}}}"#))
    };
    assert!(read(&mut tools, &mut engine, "").is_ok());
    let (kind, message) = read(&mut tools, &mut engine, r#", "longest": 50"#).expect_err("longer than that");
    assert_eq!(kind, FailureKind::Refused);
    assert!(message.contains("`parts`"), "{message}");
}

#[test]
fn everything_can_be_described() {
    let (mut tools, mut engine) = (tools(), engine());
    let mut describe = |name: &str| call(&mut tools, &mut engine, "describe", &format!(r#"{{"name": "{name}"}}"#));
    let sweep = describe("sweep").expect("a command");
    assert!(sweep.starts_with(r#"{"Command": {"name": "sweep", "about": "Takes away every object lighter than this. Then it writes that down.", "changes": true, "arguments": {"#), "{sweep}");
    assert!(sweep.contains(r#""x-unit": "kg""#) && sweep.contains(r#""title": "Count""#), "{sweep}");
    let world = describe("world").expect("a target");
    assert!(
        world.starts_with(r#"{"Target": {"#) && world.contains("#/$defs/Object") && !world.contains("kg"),
        "{world}"
    );
    let object = describe("Object").expect("a type");
    assert!(object.starts_with(r#"{"Type": {"#) && object.contains(r#""maximum": 100, "x-unit": "kg""#), "{object}");
    let (kind, message) = describe("nothing").expect_err("there is none");
    assert_eq!(
        (kind, &*message),
        (FailureKind::Refused, "there is no command, target or type `nothing`; `describe` lists all")
    );
}

#[test]
fn a_wrong_name_is_explained() {
    let (mut tools, mut engine) = (tools(), engine());
    let (kind, message) = call(&mut tools, &mut engine, "swep", "{}").expect_err("there is none");
    assert_eq!((kind, &*message), (FailureKind::UnknownCommand, "there is no command `swep`; `describe` lists all"));
    let (_, message) = call(&mut tools, &mut engine, "read", r#"{"target": "wrld"}"#).expect_err("there is none");
    assert_eq!(message, "there is no target `wrld`; there are world, settings");
}

struct Rival;

#[commands]
impl Rival {
    /// Has the name of another command.
    fn undo(&self) {}
}

#[test]
#[should_panic(expected = "two commands are called `undo`")]
fn a_name_belongs_to_one_command() {
    let _ = Tools::new().with_commands(|rival: &mut Rival| rival);
}

struct Terse;

#[commands]
impl Terse {
    /// Gives a bare number.
    fn number(&self) -> u32 {
        5
    }
}

#[test]
#[should_panic(expected = "the answer of `number` is no struct")]
fn an_answer_is_an_object() {
    let _ = Tools::new().with_commands(|terse: &mut Terse| terse);
}
