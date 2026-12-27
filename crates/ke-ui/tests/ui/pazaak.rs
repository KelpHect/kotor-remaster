//! What the player does in a game of Pazaak: on the question for the wager, with his side deck and at the table.

use std::sync::Arc;

use ke_frame::{
    Command, DrawItem, HandCard, InterfaceView, MenuView, ObjectId, PazaakCard, PazaakHelp, PazaakMove, PazaakSide,
    PazaakSideDeck, PazaakSpot, PazaakStage, PazaakTable, PazaakTurn, PazaakView, PersonView, Rect, ShownCard, Words,
};
use ke_math::Vec2;
use ke_ui::places::Pazaak;
use ke_ui::{Input, PadButton, Sound};

use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const ENTER: u8 = 0x1C;
const UP: u8 = 0xC8;
const LEFT: u8 = 0xCB;
const RIGHT: u8 = 0xCD;
const DOWN: u8 = 0xD0;

/// The player has three of the cards +1 to +6 each, none left of -1, never had any other of those that take away, and has
/// one of every card with two signs.
fn side_deck(chosen: &[PazaakCard]) -> PazaakSideDeck {
    use PazaakCard::{Double, Either, Minus, OneOrTwo, Plus, ThreesAndSixes, TieBreaker, TwosAndFours};
    let special = [TieBreaker, Double, TwosAndFours, ThreesAndSixes, OneOrTwo];
    let kinds = (1..=6).map(Plus).chain((1..=6).map(Minus)).chain((1..=6).map(Either)).chain(special);
    let mut collection = [(TieBreaker, None); 23];
    for (place, card) in collection.iter_mut().zip(kinds) {
        let left = match card {
            Plus(_) => Some(3),
            Minus(1) => Some(0),
            Either(_) => Some(1),
            _ => None,
        };
        *place = (card, left);
    }
    let mut places = [None; 10];
    for (place, card) in places.iter_mut().zip(chosen) {
        *place = Some(*card);
    }
    PazaakSideDeck { collection, chosen: places }
}

fn view(stage: PazaakStage, chosen: &[PazaakCard]) -> PazaakView {
    PazaakView {
        opponent: ObjectId::new(7),
        name: Words::Own("A card shark".into()),
        side_deck: side_deck(chosen),
        stage,
        help: None,
    }
}

fn play(pazaak: PazaakView) -> Player {
    of(Shipped::k1(), SIZE, pazaak)
}

fn of(shipped: Shipped, size: [u32; 2], pazaak: PazaakView) -> Player {
    let leader = PersonView { name: Words::Own("A gambler".into()), ..PersonView::default() };
    let menu = MenuView { people: vec![leader], ..MenuView::default() };
    let game = InterfaceView { menu: Arc::new(menu), pazaak: Some(pazaak), ..InterfaceView::default() };
    Player::with(shipped, Pazaak::default(), size, game, Scenery::default())
}

/// Every screen of the game, open and filled, with a name for its picture.
pub fn pages() -> Vec<(&'static str, Player)> {
    use PazaakCard::{Either, Minus, Plus};
    let cards = [Plus(1), Plus(1), Plus(3), Minus(1), Either(2), Either(6), Plus(6)];
    let whole: Vec<PazaakCard> = cards.iter().chain(&cards).copied().take(10).collect();
    let mut dragging = sit(table());
    dragging.point_at("BTN_PLRSIDE1");
    dragging.act(&[Input::ButtonDown]);
    dragging.point_at("BTN_PLR4");
    let mut help = sit(table());
    look(&mut help, |game| {
        let spot = PazaakSpot::AboveHand;
        game.help = Some(PazaakHelp { text: 38634, on: 38623, back: Some(38624), spot });
    });
    let mut over = sit(table());
    change_table(&mut over, |table| table.message = Some(32334));
    vec![
        ("pazaak-wager", play(view(PazaakStage::Wager { most: 50, credits: 500 }, &cards))),
        ("pazaak-side-deck", play(view(PazaakStage::SideDeck, &cards))),
        ("pazaak-side-deck-whole", play(view(PazaakStage::SideDeck, &whole))),
        ("pazaak-table", sit(table())),
        ("pazaak-table-drag", dragging),
        ("pazaak-table-help", help),
        ("pazaak-table-message", over),
    ]
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_is_whole() {
    for (_, mut player) in pages() {
        player.finds_everything_but(&[]);
        player.names_everything();
        player.keeps_everything_on_the_display();
    }
}

/// What the player has done in the game since the last time.
fn moves(player: &mut Player) -> Vec<PazaakMove> {
    let commands = std::mem::take(&mut player.output.commands);
    let play = |command| if let Command::Pazaak(play) = command { Some(play) } else { None };
    commands.into_iter().filter_map(play).collect()
}

fn drag(player: &mut Player, from: &str, to: &str) {
    player.point_at(from);
    player.act(&[Input::ButtonDown]);
    player.point_at(to);
    player.act(&[Input::ButtonUp]);
}

fn wager(most: i32) -> Player {
    play(view(PazaakStage::Wager { most, credits: 500 }, &[]))
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_says_how_much_to_play_for() {
    let mut player = wager(50);
    assert_eq!((player.screen(), player.text("LBL_WAGERVAL")), ("pazaakwager".into(), "50".into()));
    let limits = format!("{} 50\n{} 500", player.string(32321), player.string(38600));
    assert_eq!(player.text("LBL_MAXIMUM"), limits);
    // A held button acts at once, after half a second and then 15 times in a second.
    player.point_at("BTN_LESS");
    player.act(&[Input::ButtonDown]);
    assert_eq!(player.text("LBL_WAGERVAL"), "49");
    player.wait(0.49);
    assert_eq!(player.text("LBL_WAGERVAL"), "49");
    player.wait(0.02);
    player.wait(0.25);
    assert_eq!(player.text("LBL_WAGERVAL"), "45");
    player.act(&[Input::ButtonUp]);
    player.wait(5.0);
    assert_eq!(player.text("LBL_WAGERVAL"), "45");
    for key in [UP, RIGHT, RIGHT, DOWN, LEFT] {
        player.key(key);
    }
    assert_eq!(player.text("LBL_WAGERVAL"), "46");
    player.key(ENTER);
    assert_eq!(moves(&mut player), [PazaakMove::Wager(46)]);

    let mut player = wager(1);
    player.key(UP);
    player.key(DOWN);
    player.press("BTN_WAGER");
    assert_eq!(moves(&mut player), [PazaakMove::Wager(1)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_doesnt_play_is_asked_first() {
    let mut player = wager(50);
    player.press("BTN_QUIT");
    assert_eq!(player.text("LB_MESSAGE"), player.string(42424));
    player.press("BTN_CANCEL");
    player.key(ESCAPE);
    player.press("BTN_OK");
    assert_eq!(moves(&mut player), [PazaakMove::Leave]);
    let mut player = play(view(PazaakStage::SideDeck, &[]));
    player.key(ESCAPE);
    assert_eq!(player.text("LB_MESSAGE"), player.string(42424));
    player.press("BTN_OK");
    assert_eq!(moves(&mut player), [PazaakMove::Leave]);
    let mut player = play(view(PazaakStage::Table(table()), &[]));
    player.key(ESCAPE);
    assert_eq!(player.text("LB_MESSAGE"), player.string(42425));
    player.press("BTN_OK");
    assert_eq!(moves(&mut player), [PazaakMove::Leave]);
    player.game.pazaak = None;
    player.wait(0.0);
    assert!(!player.interface.is_open());
}

/// Whether anything is drawn just where a control is.
fn is_drawn(player: &mut Player, tag: &str) -> bool {
    let Rect { min, max } = player.find(tag).expect("the layout has it").place;
    let is_inside = |corner: &Vec2| (min.x..=max.x).contains(&corner.x) && (min.y..=max.y).contains(&corner.y);
    let is_there = |item: &DrawItem| matches!(item, DrawItem::Quad(quad) if quad.corners.iter().all(is_inside));
    player.drawing().items.iter().any(is_there)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn cards_go_into_the_side_deck_and_out_of_it() {
    use PazaakCard::{Either, Minus, Plus};
    let mut player = play(view(PazaakStage::SideDeck, &[Plus(2), Either(3), Minus(1)]));
    assert_eq!(player.screen(), "pazaaksetup");
    assert!(is_drawn(&mut player, "BTN_CHOSEN2") && !is_drawn(&mut player, "BTN_CHOSEN3"), "no card lies there");
    assert_eq!(["00", "10", "25"].map(|kind| player.text(&format!("LBL_AVAILNUM{kind}"))), ["3", "0", "1"]);
    assert_eq!([player.find("BTN_AVAIL11"), player.find("LBL_AVAILNUM11")], [None, None], "he never had one");
    assert_eq!([0, 1, 2, 3].map(|place| player.text(&format!("LBL_CHOSEN{place}"))), ["+2", "±3", "-1", ""]);
    assert!(player.find("BTN_AVAIL10").is_some_and(|card| card.is_disabled), "none is left of it");
    // The last place is empty.
    for card in ["BTN_AVAIL03", "BTN_AVAIL10", "BTN_CHOSEN1", "BTN_CHOSEN9"] {
        player.press(card);
    }
    assert_eq!(moves(&mut player), [PazaakMove::Choose(Plus(4)), PazaakMove::Return(1)]);
    drag(&mut player, "BTN_AVAIL00", "BTN_CHOSEN5");
    drag(&mut player, "BTN_AVAIL25", "BTN_CHOSEN0");
    drag(&mut player, "BTN_CHOSEN2", "BTN_AVAIL00");
    drag(&mut player, "BTN_CHOSEN2", "BTN_CHOSEN3");
    let expected =
        [PazaakMove::Choose(Plus(1)), PazaakMove::Return(0), PazaakMove::Choose(Either(6)), PazaakMove::Return(2)];
    assert_eq!(moves(&mut player), expected);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_game_begins_with_ten_cards() {
    let mut cards = [PazaakCard::Plus(1); 10].to_vec();
    let mut player = play(view(PazaakStage::SideDeck, &cards[..9]));
    let before = color(&mut player, "BTN_ATEXT");
    player.press("BTN_ATEXT");
    assert_eq!((player.screen(), moves(&mut player)), ("pazaaksetup".into(), vec![]));
    assert_eq!(color(&mut player, "BTN_ATEXT"), before);
    player.point_at("LBL_TITLE");
    cards[9] = PazaakCard::Either(6);
    player.game.pazaak = Some(view(PazaakStage::SideDeck, &cards));
    player.wait(0.0);
    assert_eq!(color(&mut player, "BTN_ATEXT"), before, "it was as bright when it did nothing");
    player.press("BTN_ATEXT");
    assert_eq!(player.text("LB_MESSAGE"), player.string(32322));
    player.press("BTN_OK");
    assert_eq!(moves(&mut player), [PazaakMove::Begin]);
    player.game.pazaak = Some(view(PazaakStage::Table(table()), &cards));
    player.wait(0.0);
    assert_eq!(player.screen(), "pazaakgame");
}

/// The control that the keys act on.
fn active(player: &Player) -> String {
    player.nodes().into_iter().find(|node| node.is_active).map(|node| node.tag).unwrap_or_default()
}

/// Every control that the arrow keys lead to.
fn reachable(player: &mut Player) -> Vec<String> {
    let mut seen = vec![active(player)];
    let mut ways = vec![Vec::new()];
    while let Some(way) = ways.pop() {
        for key in [UP, DOWN, LEFT, RIGHT] {
            let way = [&way[..], &[key]].concat();
            way.iter().for_each(|key| player.key(*key));
            let there = active(player);
            if !seen.contains(&there) {
                seen.push(there);
                ways.push(way.clone());
            }
            // Back to where it began.
            let first = seen[0].clone();
            player.interface.close_all();
            player.interface.open(Pazaak::default());
            player.wait(0.0);
            assert_eq!(active(player), first);
        }
    }
    seen.sort();
    seen
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_arrows_lead_to_every_card() {
    let cards = [PazaakCard::Plus(1); 10];
    let mut player = play(view(PazaakStage::SideDeck, &cards));
    let mut expected: Vec<String> = (0..10).map(|place| format!("BTN_CHOSEN{place}")).collect();
    expected.extend(
        ["00", "01", "02", "03", "04", "05", "20", "21", "22", "23", "24", "25"].map(|kind| format!("BTN_AVAIL{kind}")),
    );
    expected.push("BTN_ATEXT".into());
    expected.sort();
    assert_eq!(reachable(&mut player), expected);
    // With a controller the player changes between both halves at once.
    for (button, card) in [(PadButton::RightShoulder, "BTN_CHOSEN0"), (PadButton::LeftShoulder, "BTN_AVAIL00")] {
        player.act(&[Input::PadDown { button, is_repeat: false }]);
        assert_eq!(active(&player), card);
    }
    let mut player = play(view(PazaakStage::Table(table()), &[]));
    let expected = ["BTN_FLIP1", "BTN_PLRSIDE0", "BTN_PLRSIDE1", "BTN_PLRSIDE3", "BTN_XTEXT", "BTN_YTEXT"];
    assert_eq!(reachable(&mut player), expected);
}

/// The player has laid 10 and -3, and has +4, a card that counts -2 now, nothing and -1 in his hand. The opponent stands
/// with 18 and has won a set.
fn table() -> PazaakTable {
    use PazaakCard::{Either, Main, Minus, Plus};
    let shown = |card, value| ShownCard { card, value };
    let seen = |card, value| HandCard::Seen(shown(card, value));
    PazaakTable {
        player: PazaakSide {
            laid: vec![shown(Main(10), 10), shown(Minus(3), -3)],
            hand: [seen(Plus(4), 4), seen(Either(2), -2), HandCard::None, seen(Minus(1), -1)],
            total: 7,
            stands: false,
            sets: 0,
        },
        opponent: PazaakSide {
            laid: vec![shown(Main(9), 9), shown(Main(9), 9)],
            hand: [HandCard::Hidden, HandCard::None, HandCard::Hidden, HandCard::Hidden],
            total: 18,
            stands: true,
            sets: 1,
        },
        turn: Some(PazaakTurn::Player),
        opponent_ended: None,
        may_play: true,
        may_end: true,
        message: None,
    }
}

fn sit(table: PazaakTable) -> Player {
    play(view(PazaakStage::Table(table), &[]))
}

fn look(player: &mut Player, change: impl FnOnce(&mut PazaakView)) {
    change(player.game.pazaak.as_mut().expect("a game that goes on"));
    player.wait(0.0);
}

fn change_table(player: &mut Player, change: impl FnOnce(&mut PazaakTable)) {
    look(player, |game| {
        if let PazaakStage::Table(table) = &mut game.stage {
            change(table)
        }
    });
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_table_shows_both_sides() {
    let mut player = sit(table());
    let texts = |player: &Player, tags: &[&str]| -> Vec<String> { tags.iter().map(|tag| player.text(tag)).collect() };
    assert_eq!(texts(&player, &["LBL_PLRNAME", "LBL_NPCNAME"]), ["A gambler", "A card shark"]);
    assert_eq!(texts(&player, &["LBL_PLR0", "LBL_PLR1", "LBL_PLR2", "LBL_PLRTOTAL"]), ["10", "-3", "", "7"]);
    assert_eq!(texts(&player, &["LBL_NPC0", "LBL_NPC1", "LBL_NPCTOTAL"]), ["9", "9", "18"]);
    assert_eq!(texts(&player, &["LBL_PLRSIDE0", "LBL_PLRSIDE1", "LBL_PLRSIDE3"]), ["+4", "-2", "-1"]);
    let there = |player: &Player, tag| player.find(tag).is_some();
    assert_eq!(["BTN_PLRSIDE1", "BTN_PLRSIDE2"].map(|tag| there(&player, tag)), [true, false]);
    assert_eq!(["BTN_FLIP0", "BTN_FLIP1", "LBL_FLIPLEGEND"].map(|tag| there(&player, tag)), [false, true, true]);
    change_table(&mut player, |table| table.player.hand[1] = HandCard::None);
    assert!(!there(&player, "LBL_FLIPLEGEND"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_card_of_the_hand_is_played_or_turned() {
    let mut player = sit(table());
    player.press("BTN_PLRSIDE0");
    assert_eq!(moves(&mut player), [], "a single click does nothing");
    player.click();
    assert_eq!(moves(&mut player), [PazaakMove::Play(0)]);
    drag(&mut player, "BTN_PLRSIDE1", "BTN_PLR7");
    player.wait(1.0);
    drag(&mut player, "BTN_PLRSIDE1", "LBL_NPCNAME");
    assert_eq!(moves(&mut player), [PazaakMove::Play(1)]);
    player.act(&[Input::RightButtonDown]);
    player.point_at("BTN_PLRSIDE1");
    player.act(&[Input::RightButtonDown]);
    player.press("BTN_FLIP1");
    player.point_at("BTN_PLRSIDE0");
    player.act(&[Input::RightButtonDown]);
    assert_eq!(moves(&mut player), [PazaakMove::Flip(1), PazaakMove::Flip(1)], "the other one has a single sign");
    // The keys act on the card that the pointer was over last.
    player.key(ENTER);
    assert_eq!(moves(&mut player), [PazaakMove::Play(0)]);
    change_table(&mut player, |table| table.may_play = false);
    player.key(ENTER);
    drag(&mut player, "BTN_PLRSIDE1", "BTN_PLR7");
    player.press("BTN_FLIP1");
    assert_eq!(moves(&mut player), [PazaakMove::Flip(1)], "he may turn his cards at any time");
}

/// The color of the words on a button.
fn color(player: &mut Player, button: &str) -> [u8; 4] {
    let place = player.find(button).expect("a button").place;
    let items = player.drawing().items;
    let letter = items.iter().rev().find_map(|item| match item {
        DrawItem::Quad(quad) if quad.corners[0].x > place.min.x + 10.0 && quad.corners[2].x < place.max.x - 10.0 => {
            (quad.corners[0].y > place.min.y && quad.corners[2].y < place.max.y).then_some(quad.color)
        }
        _ => None,
    });
    letter.expect("a letter")
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_turn_ends_with_a_flash_of_the_button() {
    let mut player = sit(table());
    player.point_at("LBL_PLRNAME");
    let usual = color(&mut player, "BTN_YTEXT");
    player.press("BTN_XTEXT");
    player.act(&[Input::PadDown { button: PadButton::Y, is_repeat: false }]);
    assert_eq!(moves(&mut player), [PazaakMove::EndTurn, PazaakMove::Stand]);
    player.wait(0.1);
    let first = color(&mut player, "BTN_YTEXT");
    player.wait(0.1);
    let second = color(&mut player, "BTN_YTEXT");
    assert!(first != usual && second != first && second != usual, "{usual:?} {first:?} {second:?}");
    player.wait(0.7);
    player.wait(0.0);
    assert_eq!(color(&mut player, "BTN_YTEXT"), usual);
    // The buttons do nothing while it isn't the player's turn, and the pointer doesn't light them.
    change_table(&mut player, |table| table.may_end = false);
    player.press("BTN_YTEXT");
    player.act(&[Input::PadDown { button: PadButton::Y, is_repeat: false }]);
    assert_eq!((moves(&mut player), color(&mut player, "BTN_YTEXT")), (vec![], usual));
    for (step, buttons) in
        [(PazaakMove::EndTurn, ["BTN_XTEXT", "BTN_YTEXT"]), (PazaakMove::Stand, ["BTN_YTEXT", "BTN_XTEXT"])]
    {
        change_table(&mut player, |table| table.opponent_ended = Some(step));
        player.wait(0.2);
        let [red, other] = buttons.map(|button| color(&mut player, button));
        assert!(red[0] > red[2] && other == usual, "{red:?} {other:?}");
        player.wait(0.7);
        player.wait(0.0);
        assert_eq!(color(&mut player, buttons[0]), usual);
    }
    // With 20 points the player stands by himself.
    change_table(&mut player, |table| table.player.stands = true);
    player.wait(0.1);
    assert_eq!(color(&mut player, "BTN_YTEXT"), usual, "he has played a card of his hand");
    change_table(&mut player, |table| table.player.stands = false);
    change_table(&mut player, |table| {
        table.player.laid.push(ShownCard { card: PazaakCard::Main(10), value: 10 });
        table.player.stands = true;
    });
    player.wait(0.1);
    assert_ne!(color(&mut player, "BTN_YTEXT"), usual);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_reads_that_a_set_is_over() {
    let mut player = sit(table());
    player.sounds();
    change_table(&mut player, |table| table.message = Some(32334));
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(32334)));
    assert_eq!(player.find("BTN_CANCEL"), None);
    player.key(ENTER);
    player.key(ESCAPE);
    assert_eq!(moves(&mut player), [PazaakMove::GoOn, PazaakMove::GoOn]);
    assert_eq!(player.screen(), "confirm", "it stays until the game goes on");
    change_table(&mut player, |table| table.message = None);
    assert_eq!(player.screen(), "pazaakgame");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn explanations_lie_beside_what_they_explain() {
    let help = |text, back, spot| Some(PazaakHelp { text, on: 38623, back, spot });
    let mut player = sit(table());
    let (first, hand, end) = ("BTN_PLR0", "BTN_PLRSIDE0", "BTN_XTEXT");
    let [first, hand, end] = [first, hand, end].map(|tag| player.find(tag).expect("a control").place);
    // The box itself isn't a control, but its button is in its middle, and has the same distance from its edges for every
    // text.
    let button = |player: &Player| player.find("BTN_OK").expect("a button").place;
    look(&mut player, |game| game.help = help(38634, None, PazaakSpot::Middle));
    assert_eq!((player.text("LB_MESSAGE"), player.text("BTN_OK")), (player.string(38634), player.string(38623)));
    assert_eq!((button(&player).min.x + button(&player).max.x) / 2.0, 512.0);
    player.sounds();
    look(&mut player, |game| game.help = help(38634, None, PazaakSpot::AboveHand));
    let below = button(&player).max.y;
    assert!(below < hand.min.y && below > hand.min.y - 40.0 && button(&player).min.x > hand.min.x);
    look(&mut player, |game| game.help = help(38634, Some(38624), PazaakSpot::AboveEndTurn));
    assert_eq!(player.text("BTN_CANCEL"), player.string(38624));
    assert!(player.find("BTN_CANCEL").is_some_and(|button| button.place.max.y < end.min.y));
    look(&mut player, |game| game.help = help(38634, None, PazaakSpot::BesideFirstCard));
    assert!(button(&player).min.x > first.max.x);
    assert_eq!(player.sounds(), [], "only the first page has the sound of a box");
    player.press("BTN_OK");
    player.key(ESCAPE);
    assert_eq!(moves(&mut player), [PazaakMove::HelpOn, PazaakMove::HelpBack]);
    assert_eq!(player.sounds(), [Sound::CLICK]);
    look(&mut player, |game| game.help = None);
    assert_eq!(player.screen(), "pazaakgame");
}

/// The same collection in K2, where he also has two of the special cards but the last.
fn k2_side_deck(chosen: &[PazaakCard]) -> PazaakSideDeck {
    let mut deck = side_deck(chosen);
    deck.collection[18..22].iter_mut().for_each(|(_, left)| *left = Some(2));
    deck
}

fn k2(size: [u32; 2], stage: PazaakStage, chosen: &[PazaakCard]) -> Player {
    let view = PazaakView { side_deck: k2_side_deck(chosen), ..view(stage, &[]) };
    of(Shipped::k2(), size, view)
}

/// A table with every special card of K2 on it or in the hand.
fn k2_table() -> PazaakTable {
    use PazaakCard::{Double, Either, Main, OneOrTwo, Plus, ThreesAndSixes, TieBreaker, TwosAndFours};
    let shown = |card, value| ShownCard { card, value };
    let seen = |card, value| HandCard::Seen(shown(card, value));
    let table = table();
    PazaakTable {
        player: PazaakSide {
            laid: vec![shown(Main(4), -4), shown(Plus(3), 3), shown(TwosAndFours, 0), shown(Double, 3)],
            hand: [seen(OneOrTwo, -2), seen(TieBreaker, -1), seen(ThreesAndSixes, 0), seen(Either(5), 5)],
            sets: 2,
            ..table.player
        },
        opponent: PazaakSide { laid: vec![shown(TieBreaker, 1), shown(Either(2), -2)], sets: 1, ..table.opponent },
        ..table
    }
}

/// Every screen of the game in K2, with a name for its picture.
pub fn pages_of_k2(size: [u32; 2]) -> Vec<(&'static str, Player)> {
    use PazaakCard::{Double, Either, Minus, Plus, TieBreaker, TwosAndFours};
    let cards = [Plus(1), Minus(2), Either(3), Double, TieBreaker, TwosAndFours, Plus(6)];
    let whole = [Plus(1); 10];
    let mut looking = k2(size, PazaakStage::SideDeck, &cards);
    looking.point_at("BTN_AVAIL33");
    let mut leaving = k2(size, PazaakStage::SideDeck, &whole);
    leaving.key(ESCAPE);
    let mut waiting = k2(size, PazaakStage::Table(k2_table()), &[]);
    change_table(&mut waiting, |table| {
        (table.may_play, table.may_end, table.turn) = (false, false, Some(PazaakTurn::Opponent));
    });
    let mut help = k2(size, PazaakStage::Table(k2_table()), &[]);
    look(&mut help, |game| {
        let spot = PazaakSpot::AboveHand;
        game.help = Some(PazaakHelp { text: 38634, on: 38623, back: Some(38624), spot });
    });
    let mut over = k2(size, PazaakStage::Table(k2_table()), &[]);
    change_table(&mut over, |table| table.message = Some(32334));
    vec![
        ("pazaak-wager", k2(size, PazaakStage::Wager { most: 50, credits: 500 }, &cards)),
        ("pazaak-side-deck", looking),
        ("pazaak-side-deck-whole", k2(size, PazaakStage::SideDeck, &whole)),
        ("pazaak-leave", leaving),
        ("pazaak-table", k2(size, PazaakStage::Table(k2_table()), &[])),
        ("pazaak-table-waiting", waiting),
        ("pazaak-table-help", help),
        ("pazaak-table-message", over),
    ]
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_of_k2_is_whole() {
    for (_, mut player) in pages_of_k2(SIZE) {
        player.finds_everything_but(&[]);
        player.names_everything();
        player.keeps_everything_on_the_display();
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_tells_what_a_card_does_and_returns_all_at_once() {
    use PazaakCard::{Double, Either, OneOrTwo, Plus, TieBreaker};
    let mut player = k2(SIZE, PazaakStage::SideDeck, &[Either(3), TieBreaker, OneOrTwo]);
    assert_eq!(player.text("LBL_HELP"), player.string(128418), "the keys begin on the first card");
    for (card, text) in [("BTN_AVAIL10", 128419), ("BTN_AVAIL31", 128422), ("BTN_ATEXT", 128422)] {
        player.point_at(card);
        assert_eq!(player.text("LBL_HELP"), player.string(text), "{card}");
    }
    for card in ["BTN_CHOSEN0", "BTN_AVAIL34"] {
        player.point_at("BTN_AVAIL31");
        player.point_at(card);
        assert_eq!(player.text("LBL_HELP"), "", "{card}");
    }
    assert_eq!(player.text("LBL_AVAILNUM34"), "0", "he never had one");
    assert_eq!(player.find("BTN_AVAIL35"), None, "there is no such card");
    let shown = |player: &Player| [0, 1, 2, 3].map(|place| player.text(&format!("LBL_CHOSEN{place}")));
    assert_eq!(shown(&player), ["+3", "+1T", "1", ""]);
    // Nothing is left of these, and nothing can be taken there.
    for card in ["BTN_AVAIL10", "BTN_AVAIL34"] {
        player.press(card);
        drag(&mut player, card, "BTN_CHOSEN5");
    }
    assert_eq!(moves(&mut player), []);
    drag(&mut player, "BTN_AVAIL31", "BTN_CHOSEN0");
    assert_eq!(moves(&mut player), [PazaakMove::Return(0), PazaakMove::Choose(Double)]);
    look(&mut player, |game| game.side_deck = k2_side_deck(&[Either(3), TieBreaker, OneOrTwo, Either(4)]));
    assert_eq!(shown(&player), ["±3", "+1T", "1", "±4"], "those of the last game show the side that is up");
    player.press("BTN_CLEARCARDS");
    assert_eq!(moves(&mut player), [0, 1, 2, 3].map(PazaakMove::Return));
    // The words are dim until he has ten cards.
    player.point_at("BTN_AVAIL00");
    let dim = color(&mut player, "BTN_ATEXT");
    look(&mut player, |game| game.side_deck = k2_side_deck(&[Plus(1); 10]));
    assert_ne!(color(&mut player, "BTN_ATEXT"), dim);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_shows_its_own_cards_at_the_table() {
    let mut player = k2(SIZE, PazaakStage::Table(k2_table()), &[]);
    let shown = |player: &Player, tags: [&str; 4]| tags.map(|tag| player.text(tag));
    assert_eq!(shown(&player, ["LBL_PLR0", "LBL_PLR1", "LBL_PLR2", "LBL_PLR3"]), ["-4", "3", "0", "3"]);
    assert_eq!(shown(&player, ["LBL_NPC0", "LBL_NPC1", "LBL_NPC2", "LBL_PLRTOTAL"]), ["+1T", "-2", "", "7"]);
    let hand = ["LBL_PLRSIDE0", "LBL_PLRSIDE1", "LBL_PLRSIDE2", "LBL_PLRSIDE3"];
    assert_eq!(shown(&player, hand), ["-2", "-1T", "3&6", "+5"]);
    let pictures = ["pcards_generic_p", "pcards_pos_p", "pcards_gold_p", "pcards_dblneg_p", "pcards_dblpos_p"];
    for picture in pictures.into_iter().chain(["pz_rounds_on", "pz_playerliteoff"]) {
        let image = player.picture(picture).expect("the game has it");
        assert!(player.shows(image), "{picture}");
    }
    // Only one of the cards can be changed.
    assert_eq!(player.text("BTN_CHANGE0"), "-1");
    assert_eq!(player.find("BTN_CHANGE1"), None);
    player.press("BTN_CHANGE0");
    player.press("BTN_FLIP1");
    assert_eq!(moves(&mut player), [PazaakMove::Change(0), PazaakMove::Flip(1)]);
    assert!(player.find("LBL_CHANGELEGEND").is_some());
    change_table(&mut player, |table| table.player.hand[0] = HandCard::None);
    assert_eq!([player.find("BTN_CHANGE0"), player.find("LBL_CHANGELEGEND")], [None, None]);

    player.point_at("LBL_PLRNAME");
    let usual = color(&mut player, "BTN_YTEXT");
    change_table(&mut player, |table| table.may_end = false);
    assert_ne!(color(&mut player, "BTN_YTEXT"), usual, "it can't be used now");

    player.press("BTN_FORFEITGAME");
    assert_eq!(player.text("LB_MESSAGE"), player.string(42425));
    player.press("BTN_OK");
    assert_eq!(moves(&mut player), [PazaakMove::Leave]);
}
