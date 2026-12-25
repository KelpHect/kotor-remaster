//! The journal: how quests go on, what they bring and in which order the player reads of them.

use crate::common::goods::{fields, text};
use crate::common::{Code, Play, resref};
use ke_formats::gff::{LocString, Struct, Value};
use ke_formats::{CodePage, Game, Jrl, ResId, ResType};
use ke_frame::{Command, Gains, MenuView, PartyCommand, QuestOrder, Words};
use ke_game::{journal, view};
use ke_script::Action;

fn words(words: &str) -> Value {
    Value::LocString(LocString { strref: None, texts: vec![(0, words.as_bytes().to_vec())] })
}

/// A quest: its tag, name, priority and planet, and its entries: number, share of the experience, and whether it is over
/// then. The text of each entry is the tag and the number.
fn quest(tag: &str, name: &str, priority: u32, planet: i32, entries: &[(u32, f32, bool)]) -> Struct {
    let entry = |(id, share, is_end): &(u32, f32, bool)| {
        fields(&[
            ("ID", Value::U32(*id)),
            ("Text", words(&format!("{tag} {id}"))),
            ("XP_Percentage", Value::F32(*share)),
            ("End", Value::U16(u16::from(*is_end))),
        ])
    };
    fields(&[
        ("Tag", text(tag)),
        ("Name", words(name)),
        ("Priority", Value::U32(priority)),
        ("PlanetID", Value::I32(planet)),
        ("PlotIndex", Value::I32(1)),
        ("EntryList", Value::List(entries.iter().map(entry).collect())),
    ])
}

/// A world with a player and three quests. A plot of theirs is worth 125 points.
fn play_with_quests(game: Game) -> Play {
    let mut play = Play::with_rules(game);
    let quests = vec![
        quest("Search", "Old Friends", 4, 2, &[(10, 0.5, false), (30, 1.0, false), (50, 0.0, true)]),
        quest("race", "Swoop Race", 0, 1, &[(10, 0.0, false), (90, 0.0, true)]),
        quest("pearl", "Bright Pearl", 1, 5, &[(10, 0.0, false)]),
    ];
    let file = fields(&[("Categories", Value::List(quests))]);
    play.content.insert(ResId::new(resref("global"), ResType::JRL), Jrl::read(&file, CodePage::Western));
    play.table("plot", "2DA V2.0\n\nlabel xp\n0 none 0\n1 some 125\n");
    play.hero();
    play
}

fn add(play: &mut Play, tag: &str, state: i32, insists: bool) {
    let code = Code::new().int(i32::from(insists)).int(state).string(tag).call(Action::AddJournalQuestEntry);
    let caller = play.world.party.player;
    play.printed(caller, code);
}

fn state(play: &mut Play, tag: &str) -> i32 {
    let caller = play.world.party.player;
    let code = Code::new().string(tag).call(Action::GetJournalEntry).call(Action::PrintInteger);
    play.printed(caller, code)[0].parse().expect("a number")
}

fn menu(play: &Play) -> MenuView {
    let view = view(&play.world, &play.content, &play.output);
    MenuView { quests: view.menu.quests.clone(), ended_quests: view.menu.ended_quests.clone(), ..MenuView::default() }
}

/// The tags of the quests that go on, and of those that are over.
fn lists(play: &Play) -> [Vec<String>; 2] {
    let menu = menu(play);
    [menu.quests, menu.ended_quests].map(|list| list.quests.into_iter().map(|quest| quest.tag).collect())
}

fn experience(play: &Play) -> u32 {
    let player = play.world.objects.get(play.world.party.player).expect("the player");
    player.creature().expect("a creature").sheet.experience
}

#[test]
fn a_quest_goes_back_only_when_the_script_insists() {
    let mut play = play_with_quests(Game::K1);
    assert_eq!(state(&mut play, "search"), 0);
    add(&mut play, "SEARCH", 30, false);
    add(&mut play, "search", 10, false);
    assert_eq!(state(&mut play, "sEaRcH"), 30);
    add(&mut play, "search", -10, true);
    assert_eq!(state(&mut play, "search"), 10, "the sign doesn't count");
    add(&mut play, "nobody", 7, false);
    assert_eq!((state(&mut play, "nobody"), lists(&play)), (7, [vec!["search".to_owned()], vec![]]));
    let remove = Code::new().string("Search").call(Action::RemoveJournalQuestEntry);
    let caller = play.world.party.player;
    play.printed(caller, remove);
    assert_eq!((state(&mut play, "search"), lists(&play)), (0, [vec![], vec![]]));
}

#[test]
fn an_entry_brings_its_part_of_the_experience() {
    let mut play = play_with_quests(Game::K1);
    add(&mut play, "search", 10, false);
    assert_eq!(experience(&play), 63, "62.5 are rounded");
    add(&mut play, "search", 20, false);
    assert_eq!(experience(&play), 126, "there is no entry 20, so that of 10 counts once more");
    let shown = menu(&play).quests.quests.remove(0);
    assert_eq!((shown.name, shown.text), (Words::Own("Old Friends".to_owned()), Words::Own("Search 10".to_owned())));
    add(&mut play, "search", 30, false);
    assert_eq!((experience(&play), play.world.party.experience), (251, 251));
    add(&mut play, "nobody", 10, false);
    assert_eq!(experience(&play), 251);
}

#[test]
fn a_quest_that_is_over_moves_to_the_other_list() {
    let mut play = play_with_quests(Game::K1);
    add(&mut play, "search", 30, false);
    add(&mut play, "search", 50, false);
    assert_eq!(lists(&play), [vec![], vec!["search".to_owned()]]);
    add(&mut play, "search", 60, false);
    assert_eq!(lists(&play), [vec![], vec!["search".to_owned()]], "the last entry still counts");
    add(&mut play, "search", 10, true);
    assert_eq!(lists(&play), [vec!["search".to_owned()], vec![]]);
}

#[test]
fn the_player_chooses_the_order() {
    let mut play = play_with_quests(Game::K1);
    for tag in ["pearl", "race", "search"] {
        add(&mut play, tag, 10, false);
    }
    let sorted = |play: &mut Play, order| {
        play.step_with(vec![Command::Party(PartyCommand::SortQuests { ended: false, order })]);
        assert_eq!(menu(play).quests.order, order);
        lists(play)[0].join(" ")
    };
    assert_eq!(lists(&play)[0].join(" "), "search race pearl", "the newest first");
    assert_eq!(sorted(&mut play, QuestOrder::Name), "pearl search race");
    assert_eq!(sorted(&mut play, QuestOrder::Priority), "race pearl search");
    assert_eq!(sorted(&mut play, QuestOrder::Planet), "pearl search race", "the last planet first");
    add(&mut play, "pearl", 11, false);
    assert_eq!(
        (menu(&play).quests.order, lists(&play)[0].join(" ")),
        (QuestOrder::Received, "pearl search race".into())
    );
}

#[test]
fn an_entry_is_new_until_the_player_reads_it() {
    let mut play = play_with_quests(Game::K1);
    add(&mut play, "race", 10, false);
    let is_new = |play: &Play| menu(play).quests.quests[0].is_new;
    assert!(is_new(&play));
    play.step_with(vec![Command::Party(PartyCommand::ReadQuest("race".to_owned()))]);
    assert!(!is_new(&play));
    add(&mut play, "race", 11, false);
    assert!(is_new(&play));
}

/// What the player hears once it is free.
fn gains(play: &mut Play) -> Gains {
    let before = view(&play.world, &play.content, &play.output).summary.number;
    for _ in 0..30 {
        play.step();
        let summary = view(&play.world, &play.content, &play.output).summary;
        if summary.number != before {
            return summary.gains;
        }
    }
    Gains::default()
}

#[test]
fn the_player_hears_of_a_quest() {
    for (game, by_script) in [(Game::K1, 0), (Game::K2, 125)] {
        let mut play = play_with_quests(game);
        add(&mut play, "search", 30, false);
        let expected = Gains { journal: true, quest_changed: true, experience: by_script, ..Gains::default() };
        assert_eq!(gains(&mut play), expected, "K1 keeps quiet about the experience: {game:?}");
        play.act(|ctx| journal::advance(ctx.world, ctx.content, &"race".into(), 90));
        assert_eq!(gains(&mut play), Gains { journal: true, quest_done: true, ..Gains::default() });
        play.act(|ctx| journal::advance(ctx.world, ctx.content, &"search".into(), 30));
        assert_eq!(gains(&mut play), Gains::default(), "nothing new");
    }
    let mut play = play_with_quests(Game::K1);
    play.act(|ctx| journal::advance(ctx.world, ctx.content, &"search".into(), 10));
    assert_eq!(gains(&mut play).experience, 63, "conversations tell of it");
}

#[test]
fn the_player_reads_which_quest_goes_on() {
    let mut play = play_with_quests(Game::K1);
    play.texts(&[(32_296, "written:")]);
    add(&mut play, "race", 10, false);
    add(&mut play, "nobody_knows", 10, false);
    let notices = view(&play.world, &play.content, &play.output).menu.notices.clone();
    assert_eq!(notices.iter().map(|notice| notice.text.as_str()).collect::<Vec<_>>(), ["written: Swoop Race"]);
}
