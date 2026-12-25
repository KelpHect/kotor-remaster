use ke_formats::Game;
use ke_frame::NoticeView;

use super::{Journal, Page, bar, lessons};
use crate::{Adjust, Direction, Look, Row, RowLook, Screen, Ui, color};

/// What was said, and what the game told the player (K1 0x00626400, K2 0x00757c40).
///
/// K2 also has messages about fights here, and the effects at work on the leader. The journal leads to it there, and it
/// leads back.
#[derive(Debug)]
pub struct Messages;

const TALK: &str = "LB_DIALOG";
const NOTICES: &str = "LB_MESSAGES";
const FIGHTS: &str = "LB_COMBAT";
/// The effects that help, and those that hinder.
const EFFECTS: [&str; 2] = ["LB_EFFECTS_GOOD", "LB_EFFECTS_BAD"];

/// The kinds of messages in K2, each with its button and what is there only for it (K2 0x0075a2b0).
const KINDS: [(&str, &[&str]); 4] = [
    ("BTN_DIALOG", &[TALK]),
    ("BTN_FEEDBACK", &[NOTICES]),
    ("BTN_COMBAT", &[FIGHTS]),
    ("BTN_EFFECTS", &[EFFECTS[0], EFFECTS[1], "LBL_EFFECTS_GOOD", "LBL_EFFECTS_BAD"]),
];

/// Texts by their places in the table of all texts.
mod texts {
    pub const MESSAGES: u32 = 1563;
    pub const TALK: u32 = 371;
    pub const NOTICES: u32 = 42167;
    pub const SHOW_NOTICES: u32 = 42142;
    pub const SHOW_TALK: u32 = 42143;
}

fn talk(ui: &Ui) -> Vec<Row> {
    let line = |talk: &ke_frame::TalkView| {
        if talk.speaker.is_empty() { talk.line.clone() } else { format!("{}: {}", talk.speaker, talk.line) }
    };
    ui.game.menu.talk.iter().map(|talk| Row::fitting(line(talk)).looking(RowLook::Framed)).collect()
}

fn notices(notices: &[NoticeView]) -> Vec<Row> {
    let row = |notice: &NoticeView| {
        let color = if notice.is_warning { color::REFUSED } else { color::PLAIN };
        Row { color: Some(color), ..Row::fitting(&*notice.text).looking(RowLook::Framed) }
    };
    notices.iter().map(row).collect()
}

/// The names of the effects on the leader that help, or of those that hinder (K2 0x0075a7c0).
fn effects(ui: &mut Ui, helps: bool) -> Vec<Row> {
    let leader = ui.game.menu.people.first();
    let Some(table) = ui.table("effecticon") else { return Vec::new() };
    let number = |effect: u16, column| table.int(effect.into(), table.column(column)).unwrap_or(0);
    let effects = leader.iter().flat_map(|leader| &leader.effects).copied();
    let effects =
        effects.filter(|effect| (number(*effect, "good") != 0) == helps && number(*effect, "namestrref") != 0);
    effects.map(|effect| Row::fitting(&*ui.string(number(effect, "namestrref") as u32))).collect()
}

/// Shows lists of lines, the newest one of which is at the end (K1 0x00626b10, K2 0x00758e30).
fn show_lines(ui: &mut Ui, lists: &[(&str, Vec<Row>)]) {
    for (list, rows) in lists {
        ui.list(list, rows);
        if ui.is_first {
            ui.choose(list, rows.len().saturating_sub(1));
        }
    }
}

/// The two lists of K1, and the button that goes from one to the other.
fn show(ui: &mut Ui) {
    let is_other_list = ui.pressed("BTN_SHOW");
    if is_other_list {
        ui.habits.messages = 1 - ui.habits.messages;
    }
    let menu = &ui.game.menu;
    show_lines(ui, &[(TALK, talk(ui)), (NOTICES, notices(&menu.notices))]);
    let (shown, hidden, title, other) = if ui.habits.messages == 1 {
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
}

/// The lists of K2, each with a button. A key to the sides goes from one to the next (K2 0x00759e20).
fn show_in_k2(ui: &mut Ui) {
    let old = ui.habits.messages;
    let beyond = KINDS[old].1.iter().find_map(|tag| if tag.starts_with("LB_") { ui.beyond(tag) } else { None });
    let step = match beyond {
        Some(Direction::Left) => KINDS.len() - 1,
        Some(Direction::Right) => 1,
        _ => 0,
    };
    let pressed = KINDS.iter().position(|(button, _)| ui.pressed(button));
    let kind = pressed.unwrap_or((old + step) % KINDS.len());
    ui.habits.messages = kind;
    ui.color(KINDS[kind].0, color::LIT);
    for (_, parts) in KINDS.iter().enumerate().filter(|(number, _)| *number != kind).map(|(_, kind)| kind) {
        parts.iter().for_each(|tag| ui.hide(tag));
    }
    let menu = &ui.game.menu;
    show_lines(ui, &[(TALK, talk(ui)), (NOTICES, notices(&menu.notices)), (FIGHTS, notices(&menu.fights))]);
    for (list, helps) in EFFECTS.into_iter().zip([true, false]) {
        let rows = effects(ui, helps);
        ui.list(list, &rows);
    }
    if ui.is_first || kind != old {
        ui.activate(KINDS[kind].1[0]);
    }
}

impl Screen for Messages {
    fn look(&self) -> Look {
        Look { first: "", fleeting: &["BTN_EXIT"], ..bar::look("messages") }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        for list in [TALK, NOTICES] {
            layout.uneven(list);
            layout.choose_by_click(list);
        }
        layout.whole_rows(NOTICES);
        match layout.game() {
            Game::K1 => layout.fleeting("BTN_SHOW"),
            Game::K2 => {
                KINDS.iter().for_each(|(button, _)| layout.fleeting(button));
                layout.uneven(FIGHTS);
                layout.choose_by_click(FIGHTS);
                EFFECTS.iter().for_each(|list| layout.uneven(list));
            }
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_first {
            ui.teach(lessons::MESSAGES);
        }
        match ui.game() {
            Game::K1 => {
                show(ui);
                if !bar::run(ui, Page::Messages) {
                    bar::leave(ui, "BTN_EXIT");
                }
            }
            Game::K2 => {
                show_in_k2(ui);
                if !bar::run(ui, Page::Journal) && ui.goes_back("BTN_EXIT") {
                    ui.open(Journal::default());
                    ui.close();
                }
            }
        }
    }
}
