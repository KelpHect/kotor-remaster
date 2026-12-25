use ke_formats::TwoDa;
use ke_frame::{KeySetting, ProgramCommand};

use crate::{Look, Row, RowHeight, RowLook, Screen, Sound, Ui, color, keys};

/// Which key does what (K1 0x006edc90).
#[derive(Debug, Default)]
pub struct KeyMapping {
    actions: Vec<Action>,
    /// The kind of actions on show: moving, playing, minigames.
    page: i32,
    /// The action that waits for a new key.
    waiting: Option<usize>,
}

/// An action of `keymap.2da` that the screen shows.
#[derive(Debug)]
struct Action {
    row: u32,
    name: u32,
    page: i32,
    can_change: bool,
    /// The parts of the game in which it counts, one bit each.
    contexts: u8,
    usual: Option<u8>,
    /// The key when the screen opened, and now.
    before: Option<u8>,
    key: Option<u8>,
}

const LIST: &str = "LST_EventList";
const PAGES: [&str; 3] = ["BTN_Filter_Move", "BTN_Filter_Game", "BTN_Filter_Mini"];

/// The actions in the order of the screen (K1 0x006ed610, 0x006ecfd0).
fn actions(table: &TwoDa, changed: &[KeySetting]) -> Vec<Action> {
    let number = |row: usize, column: &str| table.int(row, table.column(column)).unwrap_or(0);
    let is = |row: usize, column: &str| number(row, column) == 1;
    let shown = |row: &usize| (is(*row, "remappable") || is(*row, "forcedisplay")) && !is(*row, "disabled");
    let mut rows: Vec<usize> = (0..table.rows()).filter(shown).collect();
    rows.sort_by_key(|row| table.int(*row, table.column("sortpos")).unwrap_or(-1));
    let action = |row: usize| {
        let usual = keys::of_keymap(number(row, "language0"));
        let change = changed.iter().find(|change| change.action == row as u32);
        let key = change.map_or(usual, |change| change.key);
        let contexts = ["icpc", "icminigame", "icpcgui", "icdialog", "icfreelook", "icmovie"];
        let contexts = contexts.iter().enumerate().map(|(bit, column)| u8::from(is(row, column)) << bit).sum();
        Action {
            row: row as u32,
            name: number(row, "actionstrref") as u32,
            page: number(row, "page"),
            can_change: !is(row, "forcedisplay"),
            contexts,
            usual,
            before: key,
            key,
        }
    };
    rows.into_iter().map(action).collect()
}

impl KeyMapping {
    /// Gives an action a key, and takes the key from every action that counts at the same time (K1 0x006ed1e0).
    fn give(&mut self, action: usize, key: u8) {
        let contexts = self.actions[action].contexts;
        for other in self.actions.iter_mut().filter(|other| other.key == Some(key) && other.contexts & contexts != 0) {
            other.key = None;
        }
        self.actions[action].key = Some(key);
    }

    /// The player pressed a key while an action waits for one (K1 0x006ee040).
    fn take_key(&mut self, ui: &mut Ui, action: usize, key: u8) {
        if key != keys::ESCAPE {
            let can_be_used = ui.table("bindablekeys").is_some_and(|table| {
                keys::row(key).and_then(|row| table.int(row, table.column("bindable"))) == Some(1)
            });
            if !can_be_used {
                ui.play(Sound::ERROR);
                return;
            }
            self.give(action, key);
        }
        self.waiting = None;
        ui.play(Sound::CLICK);
    }

    fn rows(&self, ui: &mut Ui) -> (Vec<usize>, Vec<Row>) {
        let names = ui.table("bindablekeys");
        let shown = |action: &(usize, &Action)| action.1.page == self.page;
        let row = |(number, action): (usize, &Action)| {
            let name = |key| names.as_ref()?.int(keys::row(key)?, names.as_ref()?.column("keynamestrref"));
            let look = RowLook::Key {
                key: action.key.and_then(name).map_or(String::new(), |name| ui.string(name as u32).to_string()),
                color: if action.key == action.before { color::FRAME } else { color::CHANGED },
                is_waiting: self.waiting == Some(number),
            };
            (number, Row { height: RowHeight::Text, ..Row::new(&*ui.string(action.name)).looking(look) })
        };
        self.actions.iter().enumerate().filter(shown).map(row).unzip()
    }
}

impl Screen for KeyMapping {
    fn look(&self) -> Look {
        Look { layout: "optkeymapping", first: LIST, fleeting: &PAGES, backdrop: Some("back"), ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_first
            && let Some(table) = ui.table("keymap")
        {
            self.actions = actions(&table, &ui.program.settings.keys);
        }
        if let (Some(action), Some(key)) = (self.waiting, ui.key()) {
            self.take_key(ui, action, key);
        } else if ui.goes_back("BTN_Cancel") {
            ui.close();
        }

        for (page, tag) in (0..).zip(PAGES) {
            if ui.pressed(tag) {
                (self.page, self.waiting) = (page, None);
            }
        }
        if ui.pressed("BTN_Default") {
            for action in &mut self.actions {
                action.key = action.usual;
            }
        }
        for (page, tag) in (0..).zip(PAGES) {
            ui.color(tag, if page == self.page { color::LIT } else { color::FRAME });
        }
        let (shown, rows) = self.rows(ui);
        if let Some(row) = ui.list(LIST, &rows)
            && self.actions[shown[row]].can_change
        {
            self.waiting = Some(shown[row]);
        }

        if ui.pressed("BTN_Accept") {
            let changed = self.actions.iter().filter(|action| action.key != action.usual);
            let changed = changed.map(|action| KeySetting { action: action.row, key: action.key }).collect();
            let mut settings = ui.program.settings.clone();
            if settings.keys != changed {
                settings.keys = changed;
                ui.send(ProgramCommand::ChangeSettings(Box::new(settings)));
            }
            ui.close();
        }
    }
}
