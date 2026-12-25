use ke_frame::ProgramCommand;

use super::{Page, bar};
use crate::front::{self, Saves};
use crate::{Adjust, Answer, Look, Screen, Ui};

/// The options of a running game, with saving, loading and the way out (K1 0x006ab2f0).
#[derive(Debug, Default)]
pub struct Options {
    /// The explanation on show. It stays until another button is lit.
    help: u32,
}

struct Entry {
    button: &'static str,
    /// What is explained while it is lit, by its place in the table of all texts.
    help: u32,
    open: fn(&mut Ui),
}

/// K1 0x006ab220.
const ENTRIES: [Entry; 8] = [
    Entry { button: "BTN_LOADGAME", help: 42300, open: |ui| ui.open(Saves::to_load()) },
    Entry { button: "BTN_SAVEGAME", help: 42301, open: |ui| ui.open(Saves::to_save()) },
    Entry { button: "BTN_GAMEPLAY", help: 48006, open: |ui| ui.open(front::Options::gameplay()) },
    Entry { button: "BTN_FEEDBACK", help: 48537, open: |ui| ui.open(front::Options::feedback()) },
    Entry { button: "BTN_AUTOPAUSE", help: 48572, open: |ui| ui.open(front::Options::auto_pause()) },
    Entry { button: "BTN_GRAPHICS", help: 48010, open: |ui| ui.open(front::Options::graphics()) },
    Entry { button: "BTN_SOUND", help: 48012, open: |ui| ui.open(front::Options::sound()) },
    Entry { button: "BTN_QUIT", help: 42302, open: ask_to_quit },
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
