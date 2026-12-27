//! Route files, and the player who follows them.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::{Code, Shelf, resref};
use ke_formats::dlg::{Dlg, DlgCondition, DlgLink, DlgNode};
use ke_formats::gff::{LocString, Struct};
use ke_formats::{CodePage, Game, PathPoint, Pth, ResId, ResRef, ResType, TwoDa, WalkFace, Walkmesh};
use ke_frame::{ObjectId, StepInput};
use ke_game::area::{self, Arrival};
use ke_game::door::Door;
use ke_game::faction::Factions;
use ke_game::item::{self, Item, Screen, Store};
use ke_game::object::{Creature, Hook, Kind, Object};
use ke_game::placeable::Placeable;
use ke_game::{Output, World};
use ke_math::{Vec2, Vec3};
use ke_play::route::{Choice, DoorResult, Fight, Hint, Pick, Place, Policy, Route, Step, Style};
use ke_play::{Library, Player, Sight, make_step};
use ke_rules::{Rules, testing};
use ke_script::Action;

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
        Step::Use {
            tag: "BodyBag".into(),
            holding: Some("ptar_sitharmor".into()),
            nth: 0,
            optional: false,
            timeout: 45.0
        }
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
        (Step::Equip { item: None, left: false }, Step::Leader { companion: None })
    );
    assert_eq!(read("equip a_sword left"), Step::Equip { item: Some("a_sword".into()), left: true });
    let style = Style { heal: Some(60.0), powers: vec!["stun".into()] };
    assert_eq!(read("fights heal=60 powers=stun"), Step::Style(style));
    assert_eq!(read("bash MedBayDoor timeout=20"), Step::Bash { tag: "MedBayDoor".into(), timeout: 20.0 });
    let item = |target: Option<&str>| Step::Item { item: "a_mine".into(), target: target.map(Into::into) };
    assert_eq!((read("item a_mine"), read("item a_mine on=gate")), (item(None), item(Some("gate"))));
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
        choice("autodialogue hint Kas23_chuunda_01:130=1,kas23_chuunda_01:*=r7").choice,
        Choice::Hints(vec![hint(Some(130), Pick::Place(1)), hint(None, Pick::Reply(7))])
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
    let folder =
        Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("cargo runs the tests")).join("../../engine/tests/walk");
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
    let world = shelf.begin("first");
    follow_in(shelf, world, route)
}

fn follow_in(mut shelf: Shelf, mut world: World, route: &str) -> (Player, World) {
    let mut output = Output::default();
    let mut player = Player::new(Route::read(route).expect("a route"));
    for _ in 0..60 * 60 {
        if player.go_on(&mut world, &mut shelf, &mut output).expect("the module is there").is_none() {
            return (player, world);
        }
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

/// Somebody three metres away who always says the same first and hears three replies: to the first the number `beats` grows by
/// one, to the second by ten, and both lead back. The third one ends it.
fn talker(shelf: &mut Shelf, world: &mut World) {
    let content = shelf.content("first");
    let script = |name: &str, code: Code| (ResId::new(resref(name), ResType::NCS), code.program(name));
    let begin = Code::default().object(1).string("").call(Action::BeginConversation);
    for (id, program) in
        [script("answer", begin), script("one", Code::count_beats(1)), script("ten", Code::count_beats(10))]
    {
        content.insert(id, program);
    }
    let node = |text: &str, links: &[usize], script: &str| {
        let empty = DlgNode::read(&Struct::default(), CodePage::Western);
        let link = |node: &usize| DlgLink {
            node: *node,
            condition: DlgCondition { action: empty.script.clone(), is_inverted: false },
            second_condition: DlgCondition { action: empty.script.clone(), is_inverted: false },
            is_either: false,
            shows_inactive: false,
        };
        let mut node = DlgNode { links: links.iter().map(link).collect(), delay: None, ..empty.clone() };
        node.text = LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] };
        node.script.script = ResRef::new(script).expect("a short name");
        node
    };
    let entries = vec![node("Well?", &[0, 1, 2], "")];
    let replies = vec![node("One.", &[0], "one"), node("Ten.", &[0], "ten"), node("Bye.", &[], "")];
    let start = node("", &[0], "").links;
    let empty = Dlg::read(&Struct::default(), CodePage::Western);
    content.insert(ResId::new(resref("talk"), ResType::DLG), Dlg { starts: start, entries, replies, ..empty });
    let mut guard = Object::new(Kind::Creature(Box::<Creature>::default()), "talker").at(Vec3::new(0.0, 3.0, 0.0));
    guard.talker.conversation = resref("talk");
    guard.hooks.set(Hook::Dialogue, resref("answer"));
    let guard = world.add(guard);
    area::enter(world, guard, Arrival::New);
}

#[test]
fn the_player_talks_and_answers_by_a_rule() {
    for (answers, beats) in [
        // Every reply once, the way out last.
        ("dialogue", 11),
        ("dialogue index 2", 0),
        ("dialogue index 1 1 2", 20),
        ("dialogue hint talk:*=0,talk:0=2", 0),
        // Replies by their numbers in the file, each once.
        ("dialogue hint talk:*=r2", 0),
        ("dialogue hint talk:*=r1,talk:*=r2", 10),
    ] {
        let mut shelf = Shelf::default();
        shelf.add("first", Code::default());
        let mut world = shelf.begin("first");
        talker(&mut shelf, &mut world);
        let route = format!("talk talker timeout=5\nexpect dialogue talk\n{answers}\nexpect global beats = {beats}");
        let (player, _) = follow_in(shelf, world, &route);
        assert!(player.has_passed(), "{answers}: {:?}", player.lines());
    }
}

#[test]
fn a_conversation_goes_on_while_another_line_waits() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    talker(&mut shelf, &mut world);
    let route = "autodialogue first\ntalk talker\nexpect global beats = 11 timeout=5\nautodialogue off\ntalk talker
                 idle 3\nexpect dialogue talk";
    let (player, world) = follow_in(shelf, world, route);
    assert!(player.has_passed(), "{:?}", player.lines());
    assert_eq!(world.dialogue.talk().map(|talk| talk.replies().count()), Some(3), "nobody answers any more");
}

#[test]
fn the_player_uses_doors_and_boxes() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    let mut chest = Placeable { usable: true, ..Placeable::default() };
    chest.contents.is_container = true;
    let mut locked = Door::default();
    (locked.lock.locked, locked.lock.key) = (true, "gate_key".into());
    for (kind, tag, x) in [
        (Kind::Door(Box::default()), "door", 1.0),
        (Kind::Placeable(Box::new(chest)), "chest", -1.0),
        (Kind::Door(Box::new(locked)), "gate", 0.5),
    ] {
        let thing = world.add(Object::new(kind, tag).at(Vec3::new(x, 0.0, 0.0)));
        area::enter(&mut world, thing, Arrival::New);
    }
    let route = "use door\nuse chest\ncloseloot\nopendoor door\nopendoor gate locked gate_key\nuse gate timeout=20";
    let (player, _) = follow_in(shelf, world, route);
    let lines: Vec<(bool, &str)> = player.lines().iter().map(|line| (line.passed, line.detail.as_str())).collect();
    let expected = [
        (true, "opened"),
        (true, "a screen is open"),
        (true, ""),
        (true, "closed"),
        (true, "it needs its key"),
        (false, "it is locked, key gate_key"),
    ];
    assert_eq!(lines, expected);
}

#[test]
fn the_player_breaks_open_what_is_locked() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let read = |name: &str| {
        let table = testing::tables(name)?;
        shelf.content("first").insert(ResId::new(resref(name), ResType::TWO_DA), table.clone());
        Some(table)
    };
    Rules::load(Game::K1, read).expect("the made-up tables are whole");
    let mut world = shelf.begin("first");
    let leader = world.objects.get_mut(world.party.leader()).and_then(Object::creature_mut);
    leader.expect("the player").sheet = testing::sheet(0, 1);
    let mut locked = Door::default();
    locked.lock.locked = true;
    let mut gate = Object::new(Kind::Door(Box::new(locked)), "gate").at(Vec3::new(1.0, 0.0, 0.0));
    gate.hit_points = 1;
    let gate = world.add(gate);
    area::enter(&mut world, gate, Arrival::New);
    let (player, _) = follow_in(shelf, world, "bash gate timeout=30\nbash wall");
    let lines: Vec<(bool, &str)> = player.lines().iter().map(|line| (line.passed, line.detail.as_str())).collect();
    assert_eq!(lines, [(true, ""), (false, "no door or thing has the tag wall")]);
}

#[test]
fn nobody_uses_what_he_does_not_have() {
    let (player, _) = follow("item a_mine");
    assert_eq!(player.lines()[0].detail, "the party has no a_mine");
    let (player, _) = follow("use a_mine optional\nuse a_mine timeout=1");
    let lines: Vec<(bool, &str)> = player.lines().iter().map(|line| (line.passed, line.detail.as_str())).collect();
    assert_eq!(lines, [(true, "it is gone"), (false, "no door or thing has the tag a_mine")]);
}

#[test]
fn the_player_buys_and_sells() {
    let trade = |route: &str| {
        let mut shelf = Shelf::default();
        shelf.add("first", Code::default());
        let mut world = shelf.begin("first");
        let goods = Store { mark_up: 100, mark_down: 50, sells: true, buys: true, ..Store::default() };
        let shop = world.add(Object::new(Kind::Store(Box::new(goods)), "shop"));
        area::enter(&mut world, shop, Arrival::New);
        let item = Item { cost: 10, count: 5, ..Item::default() };
        let medpacs = world.add(Object::new(Kind::Item(Box::new(item)), "medpac"));
        item::hand_over(&mut world, shelf.content("first"), medpacs, ObjectId::INVALID, shop, false);
        world.supplies.screen = Some(Screen::Store(shop));
        world.supplies.purse.credits = 35;
        let (player, world) = follow_in(shelf, world, route);
        let last = player.lines().last().expect("a line").detail.clone();
        (player.has_passed(), last, world.supplies.purse.credits)
    };
    assert_eq!(trade("buy medpac 3\nidle 1\nsell medpac 2"), (true, "for 10 credits".to_owned(), 15));
    assert_eq!(trade("buy medpac 3\nidle 1\nsell medpac 2\ncloseloot\nidle 1"), (true, String::new(), 15));
    assert_eq!(trade("buy medpac 4"), (false, "that costs 40, but the party has 35".to_owned(), 35));
    assert_eq!(trade("buy medpac 6"), (false, "only 5 of medpac in medpac x5".to_owned(), 35));
    assert_eq!(trade("closeloot\nidle 1\nbuy medpac"), (false, "no shop is open".to_owned(), 35));
}

#[test]
fn a_route_goes_on_from_the_game_that_it_saves() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::count_beats(1));
    let (mut world, mut twin) = (shelf.begin("first"), shelf.begin("first"));
    let (mut player, mut output) =
        (Player::new(Route::read("idle 10\nsave\nidle 10").expect("a route")), Output::default());
    let mut steps = Vec::new();
    while let Some(input) = player.go_on(&mut world, &mut shelf, &mut output).expect("the module is there") {
        steps.push(input);
    }
    assert!(player.has_passed(), "{:?}", player.lines());
    for input in &steps {
        make_step(&mut twin, &mut shelf, input, &mut output).expect("the module is there");
    }
    assert_eq!(world.hash(), twin.hash(), "saving and loading changes nothing");
}

#[test]
fn a_conversation_that_nobody_expects_does_not_end_a_walk() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    talker(&mut shelf, &mut world);
    let (player, world) = follow_in(shelf, world, "talk talker\ngoto 4,0 timeout=30\nexpect global beats = 11");
    assert!(player.has_passed() && world.dialogue.talk().is_none(), "{:?}", player.lines());
}

#[test]
fn nobody_talks_with_the_dead_but_a_line_can_allow_for_that() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    talker(&mut shelf, &mut world);
    let [id] = world.objects.by_tag(b"talker")[..] else { panic!("one talker") };
    world.objects.get_mut(id).expect("he is there").hit_points = -20;
    let (player, _) = follow_in(shelf, world, "talk talker optional\ntalk talker timeout=2");
    let passed: Vec<bool> = player.lines().iter().map(|line| line.passed).collect();
    assert_eq!(passed, [true, false], "{:?}", player.lines());
}

#[test]
fn a_route_ends_when_the_whole_party_is_down() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    for member in world.party.members().to_vec() {
        world.objects.get_mut(member).expect("a member").hit_points = -20;
    }
    let (player, _) = follow_in(shelf, world, "goto 4,0 timeout=50");
    let line = &player.lines()[0];
    assert!(!line.passed && line.detail == "the whole party is down" && line.seconds < 6.0, "{line:?}");
}

/// A thing beside the party that runs a script when somebody uses it.
fn usable(world: &mut World, tag: &str, script: &str) -> ObjectId {
    let thing = Placeable { usable: true, ..Placeable::default() };
    let mut thing = Object::new(Kind::Placeable(Box::new(thing)), tag).at(Vec3::new(-1.0, 0.0, 0.0));
    thing.hooks.set(Hook::Used, resref(script));
    let thing = world.add(thing);
    area::enter(world, thing, Arrival::New);
    thing
}

#[test]
fn nobody_walks_once_more_through_what_he_has_used_to_leave() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    shelf.add("second", Code::default());
    let mut world = shelf.begin("first");
    let movies_and_waypoint = (0..7).fold(Code::default(), |code, _| code.string(""));
    let leave = movies_and_waypoint.string("second").call(Action::StartNewModule);
    shelf.content("first").insert(ResId::new(resref("leave"), ResType::NCS), leave.program("leave"));
    usable(&mut world, "lift", "leave");
    let route = "idle 1\nuse lift\ngoto 900,900 through timeout=5\ngoto 900,900 through timeout=5";
    let (player, _) = follow_in(shelf, world, route);
    let lines: Vec<(bool, &str)> = player.lines().iter().map(|line| (line.passed, line.detail.as_str())).collect();
    let expected =
        [(true, ""), (true, "into second"), (true, "the leader went through already"), (false, "it takes too long")];
    assert_eq!(lines, expected);
}

#[test]
fn a_thing_can_let_somebody_else_talk() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    talker(&mut shelf, &mut world);
    let somebody = Code::default().int(-1).int(0).string("talker").call(Action::GetObjectByTag);
    let call = somebody.string("greet").call(Action::ExecuteScript);
    let greet = Code::default().call(Action::GetFirstPC).string("").call(Action::BeginConversation);
    for (name, code) in [("call", call), ("greet", greet)] {
        shelf.content("first").insert(ResId::new(resref(name), ResType::NCS), code.program(name));
    }
    let map = usable(&mut world, "map", "call");
    let (player, world) = follow_in(shelf, world, "use map");
    assert_eq!(player.lines()[0].detail, "it talks");
    assert!(world.dialogue.talk().is_some_and(|talk| talk.owner() != map));
}

/// Somebody who hates the party, some metres beside it.
fn raider(world: &mut World, x: f32) -> ObjectId {
    let raider = Object::new(Kind::Creature(Box::<Creature>::default()), "raider");
    let mut raider = raider.at(Vec3::new(x, 0.0, 0.0));
    (raider.faction, raider.hit_points) = (1, 5);
    let raider = world.add(raider);
    area::enter(world, raider, Arrival::New);
    raider
}

#[test]
fn a_fight_counts_who_fell_before_it_and_who_gives_up() {
    /// The faction that never fights.
    const NEUTRAL: i32 = 5;
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    let row = |of: i32| format!("{of} f{of} {} 50 50 50 50\n", if of == 0 { 0 } else { 50 });
    let table = format!("2DA V2.0\n\nlabel f1 f2 f3 f4 f5\n{}", (0..=NEUTRAL).map(row).collect::<String>());
    world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    for guard in world.objects.by_tag(b"guard").to_vec() {
        world.objects.get_mut(guard).expect("he is there").faction = NEUTRAL;
    }
    let raiders = [17.0, 18.0, 19.0].map(|x| raider(&mut world, x));
    // One falls while the party waits, one in the fight, and one gives up. The game makes all of them neutral.
    let ends = [(30, raiders[0], -11), (90, raiders[1], -11), (120, raiders[2], 5)];
    let mut output = Output::default();
    let mut player = Player::new(Route::read("idle 1\nfight\nfight").expect("a route"));
    for step in 0..60 * 60 {
        for (_, raider, hit_points) in ends.into_iter().filter(|(when, ..)| *when == step) {
            let raider = world.objects.get_mut(raider).expect("he is there");
            (raider.faction, raider.hit_points) = (NEUTRAL, hit_points);
        }
        let content = shelf.module(world.module.name).expect("the module is there");
        let Some(input) = player.act(Sight { world: &world, content, output: &output }) else { break };
        make_step(&mut world, &mut shelf, &input, &mut output).expect("the module is there");
    }
    let lines: Vec<(bool, &str)> = player.lines().iter().map(|line| (line.passed, line.detail.as_str())).collect();
    let expected = [(true, ""), (true, "2 fell, 1 gave up, 0 are left"), (false, "0 fell, 0 gave up, 0 are left")];
    assert_eq!(lines, expected);
}

#[test]
fn a_player_who_has_walked_away_from_a_fight_attacks_again() {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let mut world = shelf.begin("first");
    let row = |of: i32| format!("{of} f{of} {} 50 50 50 50\n", if of == 0 { 0 } else { 50 });
    let table = format!("2DA V2.0\n\nlabel f1 f2 f3 f4 f5\n{}", (0..=5).map(row).collect::<String>());
    world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let mut output = Output::default();
    // The second of the two orders at the end of the first fight is still open when he walks away.
    let route = "key r\nidle 2\nkey r\nkey r\ngoto -4,0 stop=0.5\nfight timeout=5";
    let mut player = Player::new(Route::read(route).expect("a route"));
    let mut idle_steps = 0;
    while let Some(input) = {
        let content = shelf.module(world.module.name).expect("the module is there");
        player.act(Sight { world: &world, content, output: &output })
    } {
        make_step(&mut world, &mut shelf, &input, &mut output).expect("the module is there");
        if player.lines().len() == 5 {
            let leader = world.objects.get(world.party.leader()).expect("he is there");
            assert!(player.lines().iter().all(|line| line.passed), "{:?}", player.lines());
            if leader.tasks.waiting().next().is_none() {
                idle_steps += 1;
            }
        }
    }
    assert!(idle_steps < 60, "the leader stands about for {idle_steps} steps");
}

/// The first module with a wall ten metres ahead of the party and a raider behind it.
fn walled(half_width: f32, height: f32, way_around: Vec<Vec2>) -> (Shelf, World) {
    let mut shelf = Shelf::default();
    shelf.add("first", Code::default());
    let content = shelf.content("first");
    let tables = TwoDa::read(b"2DA V2.0\n\nmodelname\n0 box\n").expect("a table");
    content.insert(ResId::new(resref("placeables"), ResType::TWO_DA), tables);
    let face = |vertices| WalkFace { vertices, surface: 0, normal: Vec3::X, distance: 0.0 };
    let corners = [(-half_width, 0.0), (half_width, 0.0), (half_width, height), (-half_width, height)];
    let wall = Walkmesh {
        in_area: false,
        position: Vec3::ZERO,
        use_points: [Vec3::ZERO; 2],
        vertices: corners.map(|(y, z)| Vec3::new(0.0, y, z)).to_vec(),
        faces: vec![face([0, 1, 2]), face([0, 2, 3])],
        neighbours: Vec::new(),
        boxes: Vec::new(),
        borders: Vec::new(),
    };
    content.insert(ResId::new(resref("box"), ResType::PWK), Arc::new(wall));
    let count = way_around.len();
    let point = |(index, position): (usize, Vec2)| PathPoint {
        position,
        leads_to: [index.wrapping_sub(1), index + 1].into_iter().filter(|other| *other < count).collect(),
    };
    let points = Pth { points: way_around.into_iter().enumerate().map(point).collect() };
    content.insert(ResId::new(resref("area"), ResType::PTH), points);
    let mut world = shelf.begin("first");
    let row = |of: i32| format!("{of} f{of} {} 50 50 50 50\n", if of == 0 { 0 } else { 50 });
    let table = format!("2DA V2.0\n\nlabel f1 f2 f3 f4 f5\n{}", (0..=5).map(row).collect::<String>());
    world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let wall = Object::new(Kind::Placeable(Box::<Placeable>::default()), "wall").at(Vec3::new(10.0, 0.0, 0.0));
    let wall = world.add(wall);
    area::enter(&mut world, wall, Arrival::New);
    raider(&mut world, 14.0);
    for guard in world.objects.by_tag(b"guard").to_vec() {
        world.objects.get_mut(guard).expect("he is there").faction = 5;
    }
    (shelf, world)
}

#[test]
fn nobody_runs_a_long_way_round_to_an_enemy_he_does_not_look_for() {
    let way_around = [(4.0, 0.0), (4.0, 55.0), (16.0, 55.0), (16.0, 0.0)].map(|(x, y)| Vec2::new(x, y));
    let (shelf, mut world) = walled(50.0, 3.0, way_around.to_vec());
    let leader = world.party.leader();
    let raider = world.objects.by_tag(b"raider")[0];
    let creature = world.objects.get_mut(raider).and_then(Object::creature_mut).expect("he is there");
    creature.combat.targets.attacked = leader;
    let (player, world) = follow_in(shelf, world, "goto 0,0 stop=0.5\nfight optional");
    assert!(player.lines().iter().all(|line| line.passed), "{:?}", player.lines());
    let place = world.objects.get(leader).expect("he is there").position();
    assert!(place.length() < 1.0, "he has gone to {place:?}");
}

#[test]
fn the_player_brings_the_leader_to_an_enemy_to_whom_he_does_not_find_the_way() {
    // Whoever looks over the wall sees the raider, and no paths lead around it.
    let (shelf, world) = walled(12.0, 1.0, Vec::new());
    let leader = world.party.leader();
    let (_, world) = follow_in(shelf, world, "fight timeout=30");
    let place = world.objects.get(leader).expect("he is there").position();
    assert!((place - Vec3::X * 14.0).length() < 3.0, "he stands at {place:?}");
}
