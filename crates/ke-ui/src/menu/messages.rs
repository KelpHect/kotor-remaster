use super::{Page, bar, lessons};
use crate::{Adjust, Look, Row, RowLook, Screen, Ui, color};

/// What was said, and what the game told the player (K1 0x00626400).
#[derive(Debug)]
pub struct Messages;

const TALK: &str = "LB_DIALOG";
const NOTICES: &str = "LB_MESSAGES";

/// Texts by their places in the table of all texts.
mod texts {
    pub const MESSAGES: u32 = 1563;
    pub const TALK: u32 = 371;
    pub const NOTICES: u32 = 42167;
    pub const SHOW_NOTICES: u32 = 42142;
    pub const SHOW_TALK: u32 = 42143;
}

impl Screen for Messages {
    fn look(&self) -> Look {
        Look { first: "", fleeting: &["BTN_SHOW", "BTN_EXIT"], ..bar::look("messages") }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        for list in [TALK, NOTICES] {
            layout.uneven(list);
            layout.choose_by_click(list);
        }
        layout.whole_rows(NOTICES);
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        if ui.is_first {
            ui.teach(lessons::MESSAGES);
        }
        let is_other_list = ui.pressed("BTN_SHOW");
        ui.habits.notices ^= is_other_list;
        let talk = menu.talk.iter().map(|talk| {
            if talk.speaker.is_empty() { talk.line.clone() } else { format!("{}: {}", talk.speaker, talk.line) }
        });
        let talk: Vec<Row> = talk.map(|line| Row::fitting(line).looking(RowLook::Framed)).collect();
        let notices = menu.notices.iter().map(|notice| {
            let color = if notice.is_warning { color::REFUSED } else { color::PLAIN };
            Row { color: Some(color), ..Row::fitting(&*notice.text).looking(RowLook::Framed) }
        });
        let notices: Vec<Row> = notices.collect();
        for (list, rows) in [(TALK, &talk), (NOTICES, &notices)] {
            ui.list(list, rows);
            if ui.is_first {
                // The newest line, at the end (K1 0x00626b10).
                ui.choose(list, rows.len().saturating_sub(1));
            }
        }
        let (shown, hidden, title, other) = if ui.habits.notices {
            (NOTICES, TALK, texts::NOTICES, texts::SHOW_TALK)
        } else {
            (TALK, NOTICES, texts::TALK, texts::SHOW_NOTICES)
        };
        ui.hide(hidden);
        if ui.is_first || is_other_list {
            ui.activate(shown);
        }
        let [heading, title, other] = [texts::MESSAGES, title, other].map(|text| ui.string(text));
        ui.text("LBL_MESSAGES", format!("{heading} - {title}"));
        ui.text("BTN_SHOW", other);
        if !bar::run(ui, Page::Messages) {
            bar::leave(ui, "BTN_EXIT");
        }
    }
}
