use ke_formats::Game;
use ke_frame::{Command, PazaakCard, PazaakMove, PazaakSideDeck, PazaakStage, ShownCard};

use super::saying::{Beside, follow_sayings};
use super::table::Table;
use super::wager::Wager;
use super::{DARK, REALLY_LEAVE, hand_words, kind, picture};
use crate::places::leaves;
use crate::{Adjust, Answer, Look, PadButton, Screen, Sound, Ui, color};

/// A game of Pazaak. It begins on the page where the player puts his side deck together, over which the question for the
/// wager lies at first (K1 0x00681a90, K2 0x00887da0).
#[derive(Debug, Default)]
pub struct Pazaak {
    /// What he is asked.
    question: Option<Question>,
    /// K2: which cards of the side deck are still there from the game before. They say something else than those that he has
    /// just chosen (0x00888d80, 0x00889dd0).
    are_old: [bool; PLACES],
    /// K2: what the page tells about the card that he looked at last.
    help: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
enum Question {
    /// Whether he wants to play with these cards.
    Begin,
    /// Whether he wants to leave.
    Leave,
}

const REALLY_BEGIN: u32 = 32322;
/// Instead of a card, for players who can't see that there is none.
const NOTHING: u32 = 363;

const BEGIN: &str = "BTN_ATEXT";
/// K2: takes all cards out of the side deck.
const CLEAR: &str = "BTN_CLEARCARDS";

/// The controls of a kind of cards: the card, what it says, and how many there are.
fn kinds(number: usize) -> [String; 3] {
    ["BTN_AVAIL", "LBL_AVAIL", "LBL_AVAILNUM"].map(|tag| format!("{tag}{}{}", number / 6, number % 6))
}

/// The controls of a card of the side deck.
fn places(number: usize) -> [String; 2] {
    ["BTN_CHOSEN", "LBL_CHOSEN"].map(|tag| format!("{tag}{number}"))
}

/// How many kinds of cards there are in both games, and how many cards in a side deck.
const KINDS: usize = 23;
const PLACES: usize = 10;

impl Screen for Pazaak {
    fn look(&self) -> Look {
        Look {
            layout: "pazaaksetup",
            first: "BTN_AVAIL00",
            unused: &["BTN_YTEXT", "BTN_AVAIL35", "LBL_AVAIL35", "LBL_AVAILNUM35"],
            backdrop: Some("pazaak"),
            boxes: Some(color::GOLD_FRAME),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        let mut tags = vec![BEGIN.to_owned()];
        for [card, label, count] in (0..KINDS).map(kinds) {
            layout.lay_on(&count, &label);
            layout.lay_on(&label, &card);
            tags.push(card);
        }
        for [card, label] in (0..PLACES).map(places) {
            layout.lay_on(&label, &card);
            tags.push(card);
        }
        for card in &tags[1..] {
            layout.loosen(card);
            layout.glow(card);
        }
        if layout.game() == Game::K2 {
            tags.push(CLEAR.to_owned());
        }
        layout.connect_all(&tags);
        layout.stay_bright(BEGIN);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(game) = &ui.game.pazaak else { return ui.close() };
        match game.stage {
            PazaakStage::Wager { most, .. } => ui.open_once(Wager::of(most)),
            PazaakStage::SideDeck => {}
            PazaakStage::Table(_) => ui.open_once(Table::default()),
        }
        follow_sayings(ui, game, &Beside::default());
        for (is_old, card) in self.are_old.iter_mut().zip(game.side_deck.chosen) {
            *is_old = card.is_some() && (*is_old || ui.is_first && ui.game() == Game::K2);
        }
        if let Some(place) = show_kinds(ui, &game.side_deck) {
            self.are_old[place] = false;
        }
        show_places(ui, &game.side_deck, &self.are_old);
        if ui.game() == Game::K2 {
            self.tell(ui, &game.side_deck);
            if ui.pressed(CLEAR) {
                for (place, _) in game.side_deck.chosen.iter().enumerate().filter(|(_, card)| card.is_some()) {
                    ui.command(Command::Pazaak(PazaakMove::Return(place as u8)));
                }
            }
        }

        // K1 0x006816f0.
        for (button, card) in [(PadButton::LeftShoulder, "BTN_AVAIL00"), (PadButton::RightShoulder, "BTN_CHOSEN0")] {
            if ui.pad_pressed(button) {
                ui.activate(card);
                ui.play(Sound::ENTER);
            }
        }
        let mut question = None;
        if game.side_deck.chosen.contains(&None) {
            ui.disable(BEGIN);
            if ui.game() == Game::K2 {
                // K2 0x0088a2b0.
                ui.color(BEGIN, color::DISABLED);
            }
        } else if ui.pressed(BEGIN) {
            question = Some((Question::Begin, REALLY_BEGIN));
        }
        if leaves(ui, None) {
            question = Some((Question::Leave, REALLY_LEAVE));
        }
        if let Some((question, text)) = question {
            self.question = Some(question);
            let text = ui.string(text);
            ui.ask(text);
        }
        if ui.answer() == Some(Answer::Yes)
            && let Some(question) = self.question.take()
        {
            ui.command(Command::Pazaak(match question {
                Question::Begin => PazaakMove::Begin,
                Question::Leave => PazaakMove::Leave,
            }));
        }
    }
}

impl Pazaak {
    /// K2: tells what the card does that the player looks at (0x0088a6b0).
    fn tell(&mut self, ui: &mut Ui, deck: &PazaakSideDeck) {
        if let Some(tag) = ui.entered() {
            if number_of(tag, "CHOSEN").is_some() {
                self.help = None;
            } else if let Some(number) = number_of(tag, "AVAIL") {
                let kind = deck.collection.get(number / 10 * 6 + number % 10);
                self.help = kind.filter(|(_, left)| left.is_some()).map(|(card, _)| effect(*card));
            }
        }
        if let Some(help) = self.help {
            let help = ui.string(help);
            ui.text("LBL_HELP", help);
        }
    }
}

/// K2: what a card does.
fn effect(card: PazaakCard) -> u32 {
    match card {
        PazaakCard::Main(_) | PazaakCard::Plus(_) => 128418,
        PazaakCard::Minus(_) => 128419,
        PazaakCard::Either(_) => 128420,
        PazaakCard::OneOrTwo => 128421,
        PazaakCard::Double => 128422,
        PazaakCard::TieBreaker => 128423,
        PazaakCard::TwosAndFours => 128424,
        PazaakCard::ThreesAndSixes => 128425,
    }
}

/// Shows the cards that the player has. A click puts one into the side deck, and he can also drag it there, in the place of
/// another one, too, which is returned then (K1 0x0067fb10, 0x0067fe80).
fn show_kinds(ui: &mut Ui, deck: &PazaakSideDeck) -> Option<usize> {
    let mut replaced = None;
    for (number, (card, left)) in deck.collection.iter().enumerate() {
        let [button, label, count] = kinds(number);
        if !ui.has(&button) {
            continue;
        }
        let Some(left) = *left else {
            if ui.game() == Game::K2 {
                // K2 0x00888d80.
                ui.picture(&button, "");
                ui.text(&label, "");
                ui.text(&count, "0");
                let nothing = ui.string(NOTHING);
                ui.name(&button, nothing);
                ui.fasten(&button);
                continue;
            }
            for tag in [button, label, count] {
                ui.hide(&tag);
            }
            continue;
        };
        ui.text(&count, left.to_string());
        ui.name(&button, kind(*card));
        if left == 0 {
            // K1 0x0067fb10.
            ui.frame(&button, DARK);
            match ui.game() {
                Game::K1 => ui.disable(&button),
                Game::K2 => ui.fasten(&button),
            }
            continue;
        }
        let place = ui.dropped(&button).and_then(|over| number_of(&over, "CHOSEN"));
        if let Some(place) = place.filter(|place| deck.chosen.get(*place).is_some_and(Option::is_some)) {
            ui.command(Command::Pazaak(PazaakMove::Return(place as u8)));
            replaced = Some(place);
        }
        if place.is_some() || ui.pressed(&button) {
            ui.command(Command::Pazaak(PazaakMove::Choose(*card)));
        }
    }
    replaced
}

/// Shows the side deck. A click takes a card out of it, and he can also drag it to the others (K1 0x0067fd10, 0x0067fed0).
fn show_places(ui: &mut Ui, deck: &PazaakSideDeck, are_old: &[bool; PLACES]) {
    for (number, (card, is_old)) in deck.chosen.iter().zip(are_old).enumerate() {
        let [button, label] = places(number);
        let Some(card) = *card else {
            // K1 0x0067cd30.
            ui.picture(&button, "");
            ui.text(&label, "");
            let nothing = ui.string(NOTHING);
            ui.name(&button, nothing);
            continue;
        };
        let words = if *is_old { hand_words(Game::K2, dealt(card)) } else { kind(card) };
        let picture = ui.of_game(picture(card, 0));
        ui.picture(&button, picture);
        ui.text(&label, &*words);
        ui.name(&button, words);
        let is_put_back = ui.dropped(&button).is_some_and(|over| number_of(&over, "AVAIL").is_some());
        if is_put_back || ui.pressed(&button) {
            ui.command(Command::Pazaak(PazaakMove::Return(number as u8)));
        }
    }
}

/// A card as it is dealt.
fn dealt(card: PazaakCard) -> ShownCard {
    let value = match card {
        PazaakCard::Main(number) | PazaakCard::Plus(number) | PazaakCard::Either(number) => number.into(),
        PazaakCard::Minus(number) => -i32::from(number),
        PazaakCard::TieBreaker | PazaakCard::OneOrTwo => 1,
        PazaakCard::Double | PazaakCard::TwosAndFours | PazaakCard::ThreesAndSixes => 0,
    };
    ShownCard { card, value }
}

/// The number in the tag of a control of a kind, such as 7 for `BTN_CHOSEN7`.
fn number_of(tag: &str, kind: &str) -> Option<usize> {
    tag.get(4..)?.strip_prefix(kind)?.parse().ok()
}
