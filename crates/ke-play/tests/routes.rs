//! Route files, and the player who follows them.

mod common;

use std::fs;
use std::path::Path;

use common::{Code, Shelf, resref};
use ke_frame::StepInput;
use ke_game::{Output, World};
use ke_math::Vec2;
use ke_play::route::{Choice, DoorResult, Fight, Hint, Place, Policy, Route, Step};
use ke_play::{Library, Player, Sight, make_step};

fn read(line: &str) -> Step {
    let route = Route::read(line).unwrap_or_else(|error| panic!("{line}: {error}"));
    route.lines.into_iter().next().unwrap_or_else(|| panic!("{line} says nothing")).step
}

#[test]
fn lines_say_what_to_do() {
    let point = |x, y| Place::Point(Vec2::new(x, y));
    let goto = |place, stop, through, timeout| Step::Goto { place, stop, slowly: false, through, timeout };
    assert_eq!(read("goto 38.6,20.7,-1.275 stop=0.8 timeout=60"), goto(point(38.6, 20.7), Some(0.8), false, 60.0));
    assert_eq!(
        read("goto end_door01 through # to the bridge"),
        goto(Place::Tag("end_door01".into()), None, true, 90.0)
    );
    assert_eq!(
        read("use BodyBag ptar_sitharmor timeout=45"),
        Step::Use { tag: "BodyBag".into(), holding: Some("ptar_sitharmor".into()), nth: 0, timeout: 45.0 }
    );
    let needs_key = DoorResult::NeedsKey("w_sithkey".into());
    assert_eq!(
        read("opendoor man26ab_door02 locked w_sithkey"),
        Step::OpenDoor { tag: "man26ab_door02".into(), result: needs_key }
    );
    assert_eq!(
        read("fight range=75 heal=65 timeout=100 optional powers=choke,lightning"),
        Step::Fight(Fight {
            range: 75.0,
            kills: None,
            heal: Some(65.0),
            powers: vec!["choke".into(), "lightning".into()],
            targets: Vec::new(),
            through: false,
            optional: true,
            timeout: 100.0,
        })
    );
    assert_eq!(
        (read("equip all"), read("leader player")),
        (Step::Equip { item: None }, Step::Leader { companion: None })
    );
}

#[test]
fn replies_are_chosen_by_a_rule() {
    let choice = |line: &str| match read(line) {
        Step::Dialogue { policy, .. } | Step::AutoDialogue(Some(policy)) => policy,
        step => panic!("{step:?}"),
    };
    assert_eq!(choice("dialogue timeout=5"), Policy { choice: Choice::First, patient: false });
    assert_eq!(
        choice("dialogue index 0,0,4 1 noskip"),
        Policy { choice: Choice::Index(vec![0, 0, 4, 1]), patient: true }
    );
    let hint = |entry, reply| Hint { dialogue: "kas23_chuunda_01".into(), entry, reply };
    assert_eq!(
        choice("autodialogue hint Kas23_chuunda_01:130=1,kas23_chuunda_01:*=0").choice,
        Choice::Hints(vec![hint(Some(130), 1), hint(None, 0)])
    );
    assert_eq!(read("autodialogue off"), Step::AutoDialogue(None));
}

#[test]
fn a_mistake_is_found_before_anybody_plays() {
    for (text, line, problem) in [
        ("idle 1\n\nfly away", 3, "there is no verb `fly`"),
        ("goto", 1, "a tag or a point is missing"),
        ("fight kill=3", 1, "nobody understands `kill=3`"),
        ("use a b c", 1, "nobody understands `c`"),
        ("idle long", 1, "`long` is not a number of seconds"),
        ("expect global X ~ 3", 1, "`~` is not one of = != < > <= >="),
        ("dialogue hint here=1", 1, "nobody understands"),
        ("module a_name_with_many_letters", 1, "is too long for a module"),
    ] {
        let error = Route::read(text).expect_err(text);
        assert_eq!(error.line, line, "{text}");
        assert!(error.problem.contains(problem), "{text}: {}", error.problem);
    }
    assert_eq!(Route::read("end\nfly away").expect("nobody reads on").lines, []);
}

#[test]
fn every_route_of_the_repository_can_be_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine/tests/walk");
    let mut routes = 0;
    for file in fs::read_dir(&folder).expect("the folder of the routes") {
        let path = file.expect("an entry").path();
        if path.extension().is_some_and(|extension| extension == "walk") {
            let text = fs::read_to_string(&path).expect("a text file");
            let route = Route::read(&text).unwrap_or_else(|error| panic!("{}, {error}", path.display()));
            assert!(!route.lines.is_empty(), "{}", path.display());
            routes += 1;
        }
    }
    assert!(routes >= 75, "only {routes}");
}

/// Follows a route in two made-up modules and gives back the player.
fn follow(route: &str) -> (Player, World) {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::count_beats(1));
    shelf.add("second", Code::count_beats(2));
    let mut world = shelf.begin("first");
    let mut output = Output::default();
    let mut player = Player::new(Route::read(route).expect("a route"));
    for _ in 0..60 * 60 {
        let content = shelf.module(world.module.name).expect("the module is there");
        let Some(input) = player.act(Sight { world: &world, content, output: &output }) else { return (player, world) };
        make_step(&mut world, &mut shelf, &input, &mut output).expect("the module is there");
    }
    panic!("the route has no end: {:?}", player.lines());
}

#[test]
fn a_route_waits_and_checks_line_by_line() {
    let (player, _) = follow(
        "module first timeout=5
         expect global beats = 0
         idle 10
         expect global beats >= 2
         expect global beats >= 4 timeout=20
         expect alive guard count=1
         expect kind guard creature
         expect near guard 3.5
         expect scriptfailures = 0
         note over",
    );
    assert!(player.has_passed(), "{:?}", player.lines());
    assert_eq!((player.lines().len(), player.helped().len()), (10, 0));
    assert_eq!(player.lines()[2].seconds, 10.0);
    let waited = &player.lines()[4];
    assert!((0.1..20.0).contains(&waited.seconds), "it waits as long as needed: {waited:?}");
}

#[test]
fn a_route_ends_at_the_first_line_that_fails() {
    let (player, _) = follow("idle 1\nexpect global beats = 77 timeout=2\nidle 1000");
    assert!(player.has_failed() && !player.has_passed());
    let [_, failed] = player.lines() else { panic!("{:?}", player.lines()) };
    assert_eq!((failed.line, failed.passed, failed.seconds), (2, false, 2.0));
    assert_eq!((failed.module, failed.detail.as_str()), (resref("first"), "it is 0"));
    assert!(failed.to_string().starts_with("line 2 FAILED: expect global beats = 77 timeout=2 | 2.0 s, first at "));
}

#[test]
fn help_from_the_console_is_noted() {
    let (player, world) = follow("module first\nscript beat\nexpect global beats = 1");
    assert!(player.has_passed(), "{:?}", player.lines());
    assert_eq!(player.helped(), ["line 2: script beat"]);
    assert_eq!(world.module.name, resref("first"));
}

#[test]
fn what_went_wrong_in_scripts_counts() {
    let mut shelf = Shelf::default();
    // The script adds two numbers that aren't there.
    shelf.add("first", Code::default().add());
    let mut world = shelf.begin("first");
    let mut output = Output::default();
    let mut player = Player::new(Route::read("idle 10\nexpect scriptfailures >= 2").expect("a route"));
    loop {
        let content = shelf.module(resref("first")).expect("the module is there");
        let Some(input) = player.act(Sight { world: &world, content, output: &output }) else { break };
        assert_eq!(input, StepInput::default());
        make_step(&mut world, &mut shelf, &input, &mut output).expect("the module is there");
    }
    assert!(player.has_passed(), "{:?}", player.lines());
    let troubles = player.troubles().list();
    assert_eq!(troubles.len(), 1, "the same fault counts up: {troubles:?}");
    assert!(troubles[0].count >= 2 && troubles[0].what.starts_with("script beat, byte "), "{troubles:?}");
}
