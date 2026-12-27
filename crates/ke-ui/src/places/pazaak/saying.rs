use std::cell::Cell;
use std::rc::Rc;

use ke_formats::Game;
use ke_frame::{Command, PazaakMove, PazaakSpot, PazaakStage, PazaakView};

use crate::message_box::{BoxPlace, Message};
use crate::{Adjust, Extent, Look, Screen, Ui, color};

/// A box over the game for as long as the game says something: an explanation, or that a set is over.
struct Saying {
    beside: Beside,
    /// Whether it says that a set or the game is over.
    is_end: bool,
    /// What the box shows.
    shown: Option<(Said, Message)>,
}

/// Where the controls are on the display beside which an explanation can lie: the player's first card on the table and in
/// his hand, and the button that ends his turn. The screen below keeps it up to date while the box is open.
pub(super) type Beside = Rc<Cell<[Option<Extent>; 3]>>;

/// What the game says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Said {
    text: u32,
    /// The words on the buttons of an explanation.
    buttons: Option<(u32, Option<u32>)>,
    spot: PazaakSpot,
}

/// What the game says right now. An explanation lies over everything else.
fn said(game: &PazaakView) -> Option<Said> {
    if let Some(help) = game.help {
        return Some(Said { text: help.text, buttons: Some((help.on, help.back)), spot: help.spot });
    }
    let PazaakStage::Table(table) = &game.stage else { return None };
    Some(Said { text: table.message?, buttons: None, spot: PazaakSpot::Middle })
}

/// Opens a box over the screen that calls this, whenever the game says something.
pub(super) fn follow_sayings(ui: &mut Ui, game: &PazaakView, beside: &Beside) {
    if let Some(said) = said(game) {
        ui.open_once(Saying { beside: Rc::clone(beside), is_end: said.buttons.is_none(), shown: None });
    }
}

impl Saying {
    fn place(&self, spot: PazaakSpot) -> BoxPlace {
        let [laid, hand, end] = self.beside.get();
        let above = |place: Option<Extent>| place.map(|place| BoxPlace::Above([place.left, place.top]));
        let place = match spot {
            PazaakSpot::Middle => None,
            PazaakSpot::BesideFirstCard => {
                laid.map(|place| BoxPlace::RightOf([place.left + place.width, place.top + place.height / 2]))
            }
            PazaakSpot::AboveHand => above(hand),
            PazaakSpot::AboveEndTurn => above(end),
        };
        place.unwrap_or_default()
    }
}

fn message(ui: &mut Ui, said: Said) -> Message {
    let mut message = Message::new(ui.string(said.text));
    if let Some((on, back)) = said.buttons {
        message.accept = Some(ui.string(on));
        message.decline = back.map(|back| ui.string(back));
        message.can_decline = back.is_some();
    }
    message
}

impl Screen for Saying {
    fn look(&self) -> Look {
        Look { layout: "confirm", first: "BTN_OK", ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        // K2 0x0088d700. Explanations are as in the layout (0x00886a70).
        if self.is_end && layout.game() == Game::K2 {
            layout.tint(color::GOLD_FRAME, color::LIT);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(said) = ui.game.pazaak.as_ref().and_then(said) else { return ui.close() };
        let place = self.place(said.spot);
        let mut message = match self.shown.take() {
            Some((shown, message)) if shown == said => message,
            before => {
                let mut message = message(ui, said);
                message.is_next_page = before.is_some();
                message
            }
        };
        message.place = place;
        message.show(ui);
        self.shown = Some((said, message));
        let is_accepted = ui.pressed("BTN_OK") || said.buttons.is_none() && ui.accepts();
        if is_accepted || ui.goes_back("BTN_CANCEL") {
            ui.command(Command::Pazaak(match said.buttons {
                None => PazaakMove::GoOn,
                Some(_) if is_accepted => PazaakMove::HelpOn,
                Some(_) => PazaakMove::HelpBack,
            }));
        }
    }
}
