use ke_frame::{Command, PazaakMove, PazaakSideDeck, PazaakStage};

use super::saying::{Beside, follow_sayings};
use super::table::Table;
use super::wager::Wager;
use super::{DARK, REALLY_LEAVE, kind, picture};
use crate::places::leaves;
use crate::{Adjust, Answer, Look, PadButton, Screen, Sound, Ui};

/// A game of Pazaak. It begins on the page where the player puts his side deck together, over which the question for the
/// wager lies at first (K1 0x00681a90).
#[derive(Debug, Default)]
pub struct Pazaak {
    /// What he is asked.
    question: Option<Question>,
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
            unused: &["BTN_YTEXT"],
            backdrop: Some("pazaak"),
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
        show_kinds(ui, &game.side_deck);
        show_places(ui, &game.side_deck);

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

/// Shows the cards that the player has. A click puts one into the side deck, and he can also drag it there (K1 0x0067fb10,
/// 0x0067fe80).
fn show_kinds(ui: &mut Ui, deck: &PazaakSideDeck) {
    for (number, (card, left)) in deck.collection.iter().enumerate() {
        let [button, label, count] = kinds(number);
        if !ui.has(&button) {
            continue;
        }
        let Some(left) = *left else {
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
            ui.disable(&button);
            continue;
        }
        let place = ui.dropped(&button).and_then(|over| number_of(&over, "CHOSEN"));
        if let Some(place) = place.filter(|place| deck.chosen.get(*place).is_some_and(Option::is_some)) {
            ui.command(Command::Pazaak(PazaakMove::Return(place as u8)));
        }
        if place.is_some() || ui.pressed(&button) {
            ui.command(Command::Pazaak(PazaakMove::Choose(*card)));
        }
    }
}

/// Shows the side deck. A click takes a card out of it, and he can also drag it to the others (K1 0x0067fd10, 0x0067fed0).
fn show_places(ui: &mut Ui, deck: &PazaakSideDeck) {
    for (number, card) in deck.chosen.iter().enumerate() {
        let [button, label] = places(number);
        let Some(card) = *card else {
            // K1 0x0067cd30.
            ui.picture(&button, "");
            let nothing = ui.string(NOTHING);
            ui.name(&button, nothing);
            continue;
        };
        ui.picture(&button, picture(card, 0));
        ui.text(&label, kind(card));
        ui.name(&button, kind(card));
        let is_put_back = ui.dropped(&button).is_some_and(|over| number_of(&over, "AVAIL").is_some());
        if is_put_back || ui.pressed(&button) {
            ui.command(Command::Pazaak(PazaakMove::Return(number as u8)));
        }
    }
}

/// The number in the tag of a control of a kind, such as 7 for `BTN_CHOSEN7`.
fn number_of(tag: &str, kind: &str) -> Option<usize> {
    tag.get(4..)?.strip_prefix(kind)?.parse().ok()
}
