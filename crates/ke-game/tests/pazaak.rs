//! A game of Pazaak from the script that starts it to the script that runs at its end.

mod common;

use common::{Code, Play, ran, resref};
use ke_formats::gff::LocString;
use ke_formats::{Game, ResRef};
use ke_frame::{
    Command, InterfaceView, ObjectId, PazaakCard, PazaakMove, PazaakSideDeck, PazaakStage, PazaakTable, PazaakTurn,
    SoundEvent, Words,
};
use ke_game::view;
use ke_script::Action;

const DECKS: &str = "2DA V2.0

  card0 card1 card2 card3 card4 card5 card6 card7 card8 card9
0 +1 +1 +2 +2 +3 +3 +4 +4 +5 +5
1 +3 -3 *4 -4 +5 -5 +5 -3 +4 -5
";

/// A player with money and two each of the cards from +1 to +5, and a script that starts a game.
fn room(game: Game, credits: i32, most: i32, tutorial: bool) -> (Play, ObjectId) {
    let mut play = Play::new(game);
    let player = play.player(0.0);
    play.creature("opponent", 1.0);
    play.table("pazaakdecks", DECKS);
    play.world.supplies.purse.credits = credits;
    play.world.supplies.cards[..5].fill(2);
    let opponent = Code::new().int(0).string("opponent").call(Action::GetObjectByTag);
    let start = opponent.int(tutorial.into()).int(most).string("ending").int(1);
    play.script("start", start.call(Action::PlayPazaak).end());
    play.script("ending", Code::new().call(Action::GetLastPazaakResult).call(Action::PrintInteger).end());
    play.run("start", player);
    (play, player)
}

fn screens(play: &Play) -> InterfaceView {
    view(&play.world, &play.content, &play.output)
}

fn is_open(play: &Play) -> bool {
    screens(play).pazaak.is_some()
}

fn side_deck(play: &Play) -> PazaakSideDeck {
    let pazaak = screens(play).pazaak.expect("a game goes on");
    assert_eq!(pazaak.stage, PazaakStage::SideDeck);
    pazaak.side_deck
}

fn table(play: &Play) -> PazaakTable {
    match screens(play).pazaak.map(|pazaak| pazaak.stage) {
        Some(PazaakStage::Table(table)) => table,
        other => panic!("not the table: {other:?}"),
    }
}

fn choose_ten(play: &mut Play) {
    let cards = (1..=5).flat_map(|value| [PazaakCard::Plus(value); 2]);
    play.step_with(cards.map(|card| Command::Pazaak(PazaakMove::Choose(card))).collect());
}

fn make(play: &mut Play, step: PazaakMove) -> Vec<(String, ObjectId)> {
    play.step_with(vec![Command::Pazaak(step)])
}

/// Which scripts ran on which objects.
type Runs = Vec<(String, ObjectId)>;

/// A game that was played to its end.
struct Played {
    /// The totals of both sides in every step.
    totals: Vec<(i32, i32)>,
    /// Whether the player had won more sets than the opponent.
    has_won: bool,
    /// What ran at the end.
    runs: Runs,
}

/// Plays to the end without cards of the hand.
fn play_on(play: &mut Play) -> Played {
    let mut totals = Vec::new();
    for _ in 0..60_000 {
        let now = table(play);
        totals.push((now.player.total, now.opponent.total));
        let has_won = now.player.sets > now.opponent.sets;
        let step = match now {
            PazaakTable { message: Some(_), .. } => Some(PazaakMove::GoOn),
            PazaakTable { may_end: true, player, .. } if player.total < 17 => Some(PazaakMove::EndTurn),
            PazaakTable { may_end: true, .. } => Some(PazaakMove::Stand),
            _ => None,
        };
        let runs = play.step_with(step.map(Command::Pazaak).into_iter().collect());
        if !is_open(play) {
            return Played { totals, has_won, runs };
        }
    }
    panic!("the game doesn't end");
}

#[test]
fn a_script_starts_a_game_and_another_reads_the_result() {
    // The chances are about three to one against a player without cards of the hand.
    let mut seen = [false; 2];
    for seed in 0..200 {
        let (mut play, _) = room(Game::K1, 0, 0, false);
        play.world.random = ke_game::Streams::new(seed);
        assert_eq!(make(&mut play, PazaakMove::Begin), []);
        assert_eq!(side_deck(&play).chosen, [None; 10], "nothing was chosen before");
        choose_ten(&mut play);
        make(&mut play, PazaakMove::Begin);
        let hands = table(&play);
        assert!(hands.player.hand.iter().all(|card| matches!(card, ke_frame::HandCard::Seen(_))));
        assert_eq!(hands.opponent.hand, [ke_frame::HandCard::Hidden; 4]);
        let game = play_on(&mut play);
        assert_eq!(game.runs, [ran("ending", ObjectId::INVALID)]);
        assert_eq!(play.output.printed, [i32::from(game.has_won).to_string()], "seed {seed}");
        seen[usize::from(game.has_won)] = true;
        if seen == [true; 2] {
            return;
        }
    }
    panic!("200 games ended the same way: {seen:?}");
}

#[test]
fn the_same_seed_gives_the_same_game() {
    let play = |seed| {
        let (mut play, _) = room(Game::K2, 0, 0, false);
        play.world.random = ke_game::Streams::new(seed);
        choose_ten(&mut play);
        make(&mut play, PazaakMove::Begin);
        play_on(&mut play).totals
    };
    assert_eq!(play(5), play(5));
    assert_ne!(play(5), play(6));
}

#[test]
fn the_table_says_how_the_opponent_ends_its_turns() {
    let (mut play, _) = room(Game::K1, 0, 0, false);
    choose_ten(&mut play);
    make(&mut play, PazaakMove::Begin);
    let mut seen = Vec::new();
    while table(&play).message.is_none() {
        let now = table(&play);
        assert!(now.opponent_ended.is_none() || now.turn == Some(PazaakTurn::Opponent));
        seen.push(now.opponent_ended);
        seen.dedup();
        // The player stands with his first card, and the opponent has all other turns of the set.
        play.step_with(now.may_end.then_some(Command::Pazaak(PazaakMove::Stand)).into_iter().collect());
    }
    let ends: Vec<PazaakMove> = seen.into_iter().flatten().collect();
    let (last, others) = ends.split_last().expect("the opponent had a turn");
    assert_eq!(*last, PazaakMove::Stand);
    assert!(!others.is_empty() && others.iter().all(|end| *end == PazaakMove::EndTurn), "{others:?}");
    let over = table(&play);
    assert!(!over.player.stands && !over.opponent.stands, "nobody stands when the set is over");
}

#[test]
fn a_new_party_has_ten_cards() {
    for (game, kinds, each) in [(Game::K1, 5, 2), (Game::K2, 10, 1)] {
        let mut play = Play::new(game);
        ke_game::module::begin(&mut play.world, &play.content);
        let collection = play.world.supplies.cards;
        assert!(collection[..kinds].iter().all(|count| *count == each), "{game:?}: {collection:?}");
        assert_eq!(collection.iter().sum::<i32>(), 10, "{game:?}");
    }
}

#[test]
fn the_wager_is_cut_to_what_the_player_has() {
    for (credits, most) in [(100, 25), (10, 10)] {
        let (mut play, player) = room(Game::K1, credits, 25, false);
        let stage = |play: &Play| screens(play).pazaak.map(|pazaak| pazaak.stage);
        assert_eq!(stage(&play), Some(PazaakStage::Wager { most, credits }));
        play.run("start", player);
        for wrong in [0, most + 1, -5] {
            make(&mut play, PazaakMove::Wager(wrong));
        }
        make(&mut play, PazaakMove::Begin);
        assert_eq!(stage(&play), Some(PazaakStage::Wager { most, credits }));
        make(&mut play, PazaakMove::Wager(7));
        choose_ten(&mut play);
        make(&mut play, PazaakMove::Begin);
        let change = if play_on(&mut play).has_won { 7 } else { -7 };
        assert_eq!(play.world.supplies.purse.credits, credits + change);
        // The player is told a quarter of a second later.
        for _ in 0..16 {
            play.step_with(Vec::new());
        }
        assert_eq!(screens(&play).summary.gains.credits, change);
    }
}

#[test]
fn the_question_for_the_wager_lies_over_the_side_deck() {
    let (mut play, _) = room(Game::K1, 100, 25, false);
    let opponent = play.world.objects.by_tag(b"opponent")[0];
    let name = LocString { strref: None, texts: vec![(0, b"Garouk".to_vec())] };
    play.world.objects.get_mut(opponent).expect("it stands there").name = name;
    let pazaak = screens(&play).pazaak.expect("a game goes on");
    assert_eq!((pazaak.opponent, pazaak.name), (opponent, Words::Own("Garouk".into())));
    assert_eq!(pazaak.side_deck.collection[0], (PazaakCard::Plus(1), Some(2)));
}

#[test]
fn whoever_has_nothing_plays_for_nothing() {
    let (play, _) = room(Game::K1, 0, 25, false);
    side_deck(&play);
}

#[test]
fn only_cards_that_the_player_has_can_be_chosen() {
    let (mut play, _) = room(Game::K1, 0, 0, false);
    for card in [PazaakCard::Plus(1), PazaakCard::Plus(1), PazaakCard::Plus(1), PazaakCard::Minus(1)] {
        make(&mut play, PazaakMove::Choose(card));
    }
    let deck = side_deck(&play);
    assert_eq!(deck.chosen[..3], [Some(PazaakCard::Plus(1)), Some(PazaakCard::Plus(1)), None]);
    assert_eq!(deck.collection[..2], [(PazaakCard::Plus(1), Some(0)), (PazaakCard::Plus(2), Some(2))]);
    assert_eq!(deck.collection[6], (PazaakCard::Minus(1), None));
    make(&mut play, PazaakMove::Return(0));
    make(&mut play, PazaakMove::Choose(PazaakCard::Plus(2)));
    let deck = side_deck(&play);
    assert_eq!(deck.chosen[..3], [Some(PazaakCard::Plus(2)), Some(PazaakCard::Plus(1)), None], "the first free place");
    assert_eq!(deck.collection[0], (PazaakCard::Plus(1), Some(1)));
}

#[test]
fn the_last_side_deck_lies_ready_as_far_as_the_cards_are_there() {
    let (mut play, player) = room(Game::K1, 0, 0, false);
    choose_ten(&mut play);
    let chosen = side_deck(&play).chosen;
    make(&mut play, PazaakMove::Begin);
    make(&mut play, PazaakMove::Leave);
    play.run("start", player);
    assert_eq!(side_deck(&play).chosen, chosen);
    make(&mut play, PazaakMove::Leave);
    play.world.supplies.cards[1] = 1;
    play.run("start", player);
    let ready = side_deck(&play).chosen;
    assert_eq!((ready[2], ready[3], ready[4]), (chosen[2], None, chosen[4]));
}

/// K1 0x0067d3d0 gives no wager to the end of the game, K2 0x0088a5c0 the one that was agreed on.
#[test]
fn leaving_before_the_table_costs_the_wager_in_k2_only() {
    for (game, at_the_wager, at_the_side_deck) in [(Game::K1, 100, 100), (Game::K2, 99, 80)] {
        let (mut play, player) = room(game, 100, 25, false);
        assert_eq!(make(&mut play, PazaakMove::Leave), [ran("ending", ObjectId::INVALID)]);
        assert_eq!((is_open(&play), play.world.supplies.purse.credits), (false, at_the_wager), "{game:?}");
        assert_eq!(play.output.printed, ["0"]);
        play.world.supplies.purse.credits = 100;
        play.run("start", player);
        make(&mut play, PazaakMove::Wager(20));
        make(&mut play, PazaakMove::Leave);
        assert_eq!(play.world.supplies.purse.credits, at_the_side_deck, "{game:?}");
    }
}

#[test]
fn leaving_the_table_loses_the_wager() {
    let (mut play, _) = room(Game::K1, 100, 25, false);
    make(&mut play, PazaakMove::Wager(25));
    choose_ten(&mut play);
    make(&mut play, PazaakMove::Begin);
    assert_eq!(make(&mut play, PazaakMove::Leave), [ran("ending", ObjectId::INVALID)]);
    assert_eq!((play.world.supplies.purse.credits, play.output.printed.as_slice()), (75, ["0".to_owned()].as_slice()));
}

#[test]
fn a_game_without_a_script_for_the_end_just_ends() {
    let (mut play, player) = room(Game::K1, 0, 0, false);
    make(&mut play, PazaakMove::Leave);
    let start = Code::new().object(ObjectId::INVALID.raw()).int(0).int(0).string("").int(1);
    play.script("start", start.call(Action::PlayPazaak).end());
    play.run("start", player);
    assert_eq!(make(&mut play, PazaakMove::Leave), []);
    assert!(!is_open(&play) && play.output.failed.is_empty() && play.output.missing.is_empty());
}

#[test]
fn a_missing_deck_leaves_the_opponent_without_cards() {
    for row in [77, -1] {
        let (mut play, player) = room(Game::K1, 0, 0, false);
        make(&mut play, PazaakMove::Leave);
        let start = Code::new().object(ObjectId::INVALID.raw()).int(0).int(0).string("").int(row);
        play.script("start", start.call(Action::PlayPazaak).end());
        play.run("start", player);
        choose_ten(&mut play);
        make(&mut play, PazaakMove::Begin);
        let hidden = if row < 0 { ke_frame::HandCard::Hidden } else { ke_frame::HandCard::None };
        assert_eq!(table(&play).opponent.hand, [hidden; 4], "row {row}: below 0 it is any row");
    }
}

/// The screens of Pazaak stop the time (K1 0x005f3810).
#[test]
fn time_stands_still_during_a_game() {
    let (mut play, player) = room(Game::K1, 0, 0, false);
    play.script("later", Code::new().string("later").call(Action::PrintString).end());
    let now = play.world.clock.now();
    let piece = Code::new().string("later").call(Action::PrintString);
    play.script("wait", Code::new().piece(piece).float(0.5).call(Action::DelayCommand).end());
    play.run("wait", player);
    (0..100).for_each(|_| assert_eq!(play.step(), []));
    assert_eq!(play.world.clock.now(), now);
    make(&mut play, PazaakMove::Leave);
    let (steps, _) = play.until_something_runs();
    assert_eq!(steps, 30, "half a second after the game");
}

#[test]
fn the_tutorial_begins_with_the_side_deck() {
    let (mut play, _) = room(Game::K1, 0, 0, true);
    let page = |play: &Play| screens(play).pazaak.and_then(|pazaak| pazaak.help).map(|help| help.text);
    assert_eq!(page(&play), Some(0x96e3));
    make(&mut play, PazaakMove::Choose(PazaakCard::Plus(1)));
    assert_eq!(side_deck(&play).chosen, [None; 10], "the box lies over the cards");
    make(&mut play, PazaakMove::HelpOn);
    make(&mut play, PazaakMove::HelpOn);
    assert_eq!(page(&play), Some(0x96e5));
    make(&mut play, PazaakMove::HelpOn);
    assert_eq!(page(&play), None);
    choose_ten(&mut play);
    make(&mut play, PazaakMove::Begin);
    assert_eq!(page(&play), Some(0x96e7), "the rules come at the table");
}

#[test]
fn the_screens_have_their_sounds() {
    let (mut play, player) = room(Game::K1, 0, 0, false);
    let interface = |play: &Play| -> Vec<u8> {
        let rows = play.output.sounds.iter();
        rows.filter_map(|sound| if let SoundEvent::Interface(row) = sound { Some(*row) } else { None }).collect()
    };
    assert_eq!(interface(&play), [4]);
    make(&mut play, PazaakMove::Leave);
    assert_eq!(interface(&play), [5]);
    play.run("start", player);
    choose_ten(&mut play);
    make(&mut play, PazaakMove::Begin);
    let names: Vec<ResRef> = play
        .output
        .sounds
        .iter()
        .filter_map(|sound| if let SoundEvent::Play(sound) = sound { Some(sound.name) } else { None })
        .collect();
    assert_eq!(names, [resref("mgs_startturn")]);
}

#[test]
fn a_game_goes_on_after_it_was_stored() {
    let (mut play, _) = room(Game::K2, 0, 0, false);
    choose_ten(&mut play);
    make(&mut play, PazaakMove::Begin);
    (0..200).for_each(|_| drop(play.step()));
    let mut other = Play::new(Game::K2);
    std::mem::swap(&mut other.content, &mut play.content);
    other.world = ke_game::World::restore(&play.world.store()).expect("it was just stored");
    std::mem::swap(&mut other.content, &mut play.content);
    assert_eq!(other.world, play.world);
}
