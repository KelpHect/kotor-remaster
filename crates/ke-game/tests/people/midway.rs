//! A campaign that begins in the middle of its story.

use crate::common::{Code, Play, resref};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_game::{Begun, Global, Met, Midway, Noted, Owned, item, party};
use ke_rules::{Alignment, ClassId};
use ke_script::Action;

/// A story in which somebody has met one companion and found two of one thing.
fn story() -> Midway {
    let from = || "a script".to_owned();
    Midway {
        module: resref("later"),
        waypoint: String::new(),
        class: ClassId(0),
        experience: 6000,
        alignment: 70,
        credits: 500,
        globals: vec![Noted { name: "met".to_owned(), value: Global::Number(5), from: from() }],
        companions: vec![Met { number: 0, template: resref("friend"), influence: 55, from: from() }],
        puppets: Vec::new(),
        items: vec![Owned { item: resref("ring"), count: 2, from: from() }],
        quests: vec![Begun { tag: "search".to_owned(), state: 20, from: from() }],
    }
}

/// A new campaign in which that story can have happened.
fn beginning() -> Play {
    let mut play = Play::with_rules(Game::K2);
    for (name, value) in [("met", 0), ("G_PC_Align_Val", 50), ("G_PC_LEVEL", 0)] {
        play.world.globals.declare(name, Global::Number(value));
    }
    play.utc("friend", &[], &[], &[("GoodEvil", Value::U8(30))]);
    play.uti("ring", 0, &[]);
    play.hero();
    play
}

#[test]
fn everything_that_has_happened_is_there_when_the_story_goes_on() {
    let mut play = beginning();
    story().prepare(&mut play.world, &play.content).expect("everything is there");

    let player = play.world.party.player;
    let hero = play.object(player).creature().expect("a creature");
    assert_eq!((hero.sheet.level(), hero.sheet.experience), (7, 6000), "it has taken all levels at once");
    assert_eq!(hero.sheet.alignment, Alignment::new(70));
    assert_eq!(play.world.globals.get("G_PC_Align_Val"), Some(&Global::Number(70)));
    assert_eq!(play.world.globals.get("met"), Some(&Global::Number(5)));
    assert_eq!(play.world.journal.state(b"search"), 20);
    assert_eq!(item::purse(&play.world, player).expect("a creature").credits, 500);
    assert_eq!(play.inventory(player), [("ring".to_owned(), 1), ("ring".to_owned(), 1)], "rings don't stack");
    assert_eq!(play.world.party.companions[0].influence, 55);
    let ask = |action| Code::new().int(0).call(action).call(Action::PrintInteger);
    assert_eq!(play.printed(player, ask(Action::IsAvailableCreature)), ["1"], "the companion can come along");
    assert_eq!(play.world.party.summary, party::Summary::default(), "nobody is told now");
}

#[test]
fn a_story_that_needs_what_the_game_does_not_have_says_what() {
    let failure = |change: fn(&mut Midway)| {
        let mut play = beginning();
        let mut story = story();
        change(&mut story);
        story.prepare(&mut play.world, &play.content).expect_err("something is missing")
    };
    assert_eq!(failure(|story| story.globals[0].name = "unknown".to_owned()), "the global variable unknown");
    assert_eq!(failure(|story| story.companions[0].template = resref("nobody")), "the companion nobody");
    assert_eq!(failure(|story| story.items[0].item = resref("nothing")), "the item nothing");
}
