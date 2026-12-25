use std::sync::Arc;

use ke_frame::Command;

use crate::front::credits::{self, LIST};
use crate::message_box::Message;
use crate::{Adjust, Look, Screen, Ui};

/// The box that says that the whole party has fallen (K1 0x005f7200).
#[derive(Debug)]
pub(super) struct Defeat {
    message: Message,
}

/// What it says, by its place in the table of all texts.
pub(super) const DEFEAT: u32 = 42351;

impl Defeat {
    pub(super) fn new(text: Arc<str>) -> Self {
        Self { message: Message::new(text) }
    }
}

impl Screen for Defeat {
    fn look(&self) -> Look {
        Look { layout: "confirm", first: "BTN_OK", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.game.ending.is_none() {
            return ui.close();
        }
        self.message.show(ui);
        if ui.goes_back("BTN_OK") {
            ui.command(Command::SkipMovie);
            ui.close();
        }
    }
}

/// The credits that a script lets roll. The game knows which of them are on show.
#[derive(Debug)]
pub(super) struct Credits;

impl Screen for Credits {
    fn look(&self) -> Look {
        credits::look()
    }

    fn adjust(&self, layout: &mut Adjust) {
        credits::adjust(layout);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(credits) = &ui.game.credits else { return ui.close() };
        let text = ui.words(&credits.text);
        match credits.rolled {
            None => credits::show_card(ui, &text, credits.opacity),
            Some(rolled) => {
                let way = credits::show_long(ui, &text);
                ui.scroll_to(LIST, (rolled * way as f32) as i32);
            }
        }
        // K1 0x0068f350.
        if ui.wants_back() || ui.accepts() || ui.pressed(LIST) || ui.clicked_beside() {
            ui.command(Command::SkipMovie);
        }
    }
}
