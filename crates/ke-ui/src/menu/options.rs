use ke_frame::ProgramCommand;

use super::{Page, bar};
use crate::front::{self, Saves};
use crate::{Adjust, Answer, Both, Look, Screen, Ui};

/// The options of a running game, with saving, loading and the way out (K1 0x006ab2f0, K2 0x008a1170).
#[derive(Debug, Default)]
pub struct Options {
    /// The explanation on show. It stays until another button is lit.
    help: Both<u32>,
}

struct Entry {
    button: &'static str,
    /// What is explained while it is lit, by its place in the table of all texts.
    help: Both<u32>,
    open: fn(&mut Ui),
}

/// K1 0x006ab220, K2 0x008a2210.
const ENTRIES: [Entry; 8] = [
    Entry { button: "BTN_LOADGAME", help: Both(42300, 42300), open: |ui| ui.open(Saves::to_load()) },
    Entry { button: "BTN_SAVEGAME", help: Both(42301, 42301), open: |ui| ui.open(Saves::to_save()) },
    Entry { button: "BTN_GAMEPLAY", help: Both(48006, 42273), open: |ui| ui.open(front::Options::gameplay()) },
    Entry { button: "BTN_FEEDBACK", help: Both(48537, 136_314), open: |ui| ui.open(front::Options::feedback()) },
    Entry { button: "BTN_AUTOPAUSE", help: Both(48572, 42275), open: |ui| ui.open(front::Options::auto_pause()) },
    Entry { button: "BTN_GRAPHICS", help: Both(48010, 48687), open: |ui| ui.open(front::Options::graphics()) },
    Entry { button: "BTN_SOUND", help: Both(48012, 48688), open: |ui| ui.open(front::Options::sound()) },
    Entry { button: "BTN_QUIT", help: Both(42302, 42302), open: ask_to_quit },
];

fn ask_to_quit(ui: &mut Ui) {
    let question = ui.string(ASK_QUIT);
    ui.ask(question);
}

const ASK_QUIT: u32 = 42348;

impl Screen for Options {
    fn look(&self) -> Look {
        Look { first: "BTN_LOADGAME", fleeting: &["BTN_EXIT"], ..bar::look("optionsingame") }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        for entry in &ENTRIES {
            layout.pulse_frame(entry.button);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.answer() == Some(Answer::Yes) {
            ui.send(ProgramCommand::ToMainMenu);
        }
        let entered = ENTRIES.iter().find(|entry| ui.entered() == Some(entry.button));
        self.help = entered.map_or(self.help, |entry| entry.help);
        let help = ui.string(self.help);
        ui.description("LB_DESC", &*help);
        for entry in &ENTRIES {
            if ui.pressed(entry.button) {
                (entry.open)(ui);
            }
        }
        if !bar::run(ui, Page::Options) {
            bar::leave(ui, "BTN_EXIT");
        }
    }
}
