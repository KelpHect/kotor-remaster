use std::sync::Arc;

use ke_frame::{Command, ProgramCommand};

use crate::front::Saves;
use crate::front::credits::{self, LIST};
use crate::message_box::Message;
use crate::{Adjust, Look, Screen, Ui};

/// The box that says that the whole party has fallen (K1 0x005f7200). K2 has [`WayOn`] instead.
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
        if ui.goes_back("BTN_OK") || ui.accepts() {
            ui.command(Command::SkipMovie);
            ui.close();
        }
    }

    fn in_k2(self) -> Box<dyn Screen> {
        Box::new(WayOn { wait: 0.5 })
    }
}

/// How K2 lets the player go on after a defeat: with the last save, another one, or the main menu (K2 0x00760210).
#[derive(Debug)]
struct WayOn {
    /// How many seconds the buttons do nothing, so that nobody presses one by chance.
    wait: f32,
}

const LAST_SAVE: &str = "BTN_LASTSAVE";
const SAVES: &str = "BTN_LOADGAME";
const QUIT: &str = "BTN_QUIT";

/// The text that says that there are no saves.
const NO_SAVES: u32 = 42491;

impl Screen for WayOn {
    fn look(&self) -> Look {
        Look { layout: "gameover", first: LAST_SAVE, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.game.ending.is_none() {
            return ui.close();
        }
        self.wait -= ui.seconds;
        if self.wait > 0.0 {
            return [LAST_SAVE, SAVES, QUIT].iter().for_each(|button| ui.dim(button));
        }
        let saves = &ui.program.saves;
        if ui.pressed(LAST_SAVE) {
            // K2 0x00760aa0.
            match saves.iter().max_by_key(|save| save.saved) {
                Some(save) => ui.send(ProgramCommand::Load { folder: save.folder.clone() }),
                None => {
                    let text = ui.string(NO_SAVES);
                    ui.tell(text);
                }
            }
        } else if ui.pressed(SAVES) && !saves.is_empty() {
            ui.open(Saves::to_load());
        } else if ui.goes_back(QUIT) {
            ui.send(ProgramCommand::ToMainMenu);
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
