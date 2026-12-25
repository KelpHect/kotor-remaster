use ke_frame::{Activity, ProgramCommand, SaveView};

use crate::{Adjust, Answer, Look, PadButton, Row, RowHeight, RowLook, Screen, Ui, color};

/// The list of saved games, to load one or to save the running game (K1 0x006cc680).
#[derive(Debug)]
pub struct Saves {
    is_saving: bool,
    /// What the player was asked, until the answer is there.
    asked: Option<Asked>,
}

#[derive(Debug)]
enum Asked {
    /// Whether to end the running game for this save.
    Load(String),
    /// Whether to replace this save, and then its name.
    Replace(String, String),
    /// The name of a save that replaces this one or is new.
    Name(Option<String>),
    /// Whether to delete this save.
    Delete(String),
}

const LIST: &str = "LB_GAMES";
const PORTRAITS: [&str; 3] = ["LBL_PM1", "LBL_PM2", "LBL_PM3"];

/// Texts by their places in the table of all texts.
mod texts {
    pub const LOAD_GAME: u32 = 1585;
    pub const SAVE: u32 = 1587;
    pub const SAVE_GAME: u32 = 1588;
    pub const LOAD: u32 = 1589;
    pub const NEW_SLOT: u32 = 1590;
    pub const REPLACE: u32 = 1591;
    pub const DELETE: u32 = 1592;
    pub const AUTO_SAVE: u32 = 1593;
    pub const END_GAME: u32 = 32155;
    pub const NO_SAVES: u32 = 42491;
    pub const QUICK_SAVE: u32 = 47991;
    pub const PLAYED: u32 = 48205;
    pub const NUMBERED: u32 = 48519;
    pub const ENTER_NAME: u32 = 49078;
}

impl Saves {
    /// To load one.
    pub fn to_load() -> Self {
        Self { is_saving: false, asked: None }
    }

    /// To save the running game.
    pub fn to_save() -> Self {
        Self { is_saving: true, asked: None }
    }

    /// The saves on the list. The quick and the automatic save can't be chosen to save into (K1 0x006cc160).
    fn shown<'v>(&self, ui: &Ui<'v>) -> Vec<&'v SaveView> {
        ui.program.saves.iter().filter(|save| !self.is_saving || save.number > 1).collect()
    }

    fn act_on_answer(&mut self, ui: &mut Ui) {
        let Some(answer) = ui.answer() else { return };
        match (self.asked.take(), answer) {
            (Some(Asked::Load(folder)), Answer::Yes) => ui.send(ProgramCommand::Load { folder }),
            (Some(Asked::Delete(folder)), Answer::Yes) => ui.send(ProgramCommand::DeleteSave { folder }),
            (Some(Asked::Replace(folder, name)), Answer::Yes) => {
                self.asked = Some(Asked::Name(Some(folder)));
                ui.open(SaveName { name });
            }
            (Some(Asked::Name(folder)), Answer::Text(name)) => ui.send(ProgramCommand::Save { folder, name }),
            _ => {}
        }
    }

    /// The player wants to load or replace this save, or to make a new one.
    fn choose(&mut self, ui: &mut Ui, save: Option<&SaveView>) {
        let folder = save.map(|save| save.folder.clone());
        match (self.is_saving, save, folder) {
            (true, Some(save), Some(folder)) => {
                self.asked = Some(Asked::Replace(folder, save.name.clone()));
                let question = ui.string(texts::REPLACE);
                ui.ask(question);
            }
            (true, ..) => {
                self.asked = Some(Asked::Name(None));
                ui.open(SaveName { name: String::new() });
            }
            (false, _, Some(folder)) if ui.program.activity == Activity::Playing => {
                self.asked = Some(Asked::Load(folder));
                let question = ui.string(texts::END_GAME);
                ui.ask(question);
            }
            (false, _, Some(folder)) => ui.send(ProgramCommand::Load { folder }),
            (false, _, None) => {}
        }
    }
}

/// The text of a save on the list (K1 0x006c9780).
fn title(ui: &mut Ui, save: &SaveView) -> String {
    let (hours, minutes) = ((save.played / 3600).to_string(), (save.played / 60 % 60).to_string());
    let kind = match save.number {
        0 => texts::QUICK_SAVE,
        1 => texts::AUTO_SAVE,
        number => {
            let number = (number - 1).to_string();
            return ui.phrase(texts::NUMBERED, &[&number, &hours, &minutes, &save.name]);
        }
    };
    format!("{}{}", ui.string(kind), ui.phrase(texts::PLAYED, &[&hours, &minutes]))
}

/// Shows what is known about a save, or that it would be a new one (K1 0x006c89d0).
fn show_details(ui: &mut Ui, save: Option<&SaveView>) {
    // The planet and the place are one text, such as "Taris - Hideout".
    let area = save.map_or("", |save| &save.area);
    let (planet, place) = area.split_once('-').unwrap_or((area, ""));
    ui.text("LBL_PLANETNAME", planet.trim_end());
    ui.text("LBL_AREANAME", place.trim_start());
    for (number, tag) in PORTRAITS.into_iter().enumerate() {
        ui.picture(tag, save.and_then(|save| save.portraits.get(number)).map_or("", String::as_str));
    }
    ui.picture("LBL_SCREENSHOT", save.map_or("", |save| &save.picture));
    match save {
        None => {
            let new = ui.string(texts::NEW_SLOT);
            ui.text("LBL_SCREENSHOT", new);
        }
        Some(save) if save.has_cheated => {
            ui.text("LBL_SCREENSHOT", "Cheat Used");
            ui.color("LBL_SCREENSHOT", color::LIT);
        }
        Some(_) => {}
    }
}

impl Screen for Saves {
    fn look(&self) -> Look {
        Look {
            layout: "saveload",
            first: LIST,
            fleeting: &["BTN_SAVELOAD", "BTN_BACK", "BTN_DELETE"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let saves = self.shown(ui);
        if saves.is_empty() && !self.is_saving {
            let nothing = ui.string(texts::NO_SAVES);
            ui.close();
            ui.tell(nothing);
            return;
        }
        self.act_on_answer(ui);

        let (heading, button) =
            if self.is_saving { (texts::SAVE_GAME, texts::SAVE) } else { (texts::LOAD_GAME, texts::LOAD) };
        for (tag, text) in [("LBL_PANELNAME", heading), ("BTN_SAVELOAD", button)] {
            let text = ui.string(text);
            ui.text(tag, text);
        }
        let row = |text: String| Row { height: RowHeight::Fixed(42), ..Row::new(text).looking(RowLook::Framed) };
        // A new save comes first when saving.
        let first = usize::from(self.is_saving);
        let mut rows = Vec::with_capacity(saves.len() + first);
        if self.is_saving {
            rows.push(row(ui.string(texts::NEW_SLOT).to_string()));
        }
        rows.extend(saves.iter().map(|save| row(title(ui, save))));
        let pressed = ui.list(LIST, &rows).is_some();
        let save = ui.chosen(LIST).and_then(|row| saves.get(row.checked_sub(first)?).copied());

        show_details(ui, save);
        if save.is_none() {
            ui.disable("BTN_DELETE");
        }
        if let (true, Some(save)) = (ui.pressed("BTN_DELETE") || ui.pad_pressed(PadButton::X), save) {
            self.asked = Some(Asked::Delete(save.folder.clone()));
            let question = ui.string(texts::DELETE);
            ui.ask(question);
        } else if ui.pressed("BTN_SAVELOAD") || pressed {
            self.choose(ui, save);
        } else if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}

/// Asks for the name of a save (K1 0x006cae70).
#[derive(Debug)]
struct SaveName {
    name: String,
}

impl Screen for SaveName {
    fn look(&self) -> Look {
        Look { layout: "savename", first: "EDITBOX", fleeting: &["BTN_OK", "BTN_CANCEL"], ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_first {
            ui.point_at("BTN_OK");
        }
        ui.edit("EDITBOX", &mut self.name, 16, "");
        let name = ui.string(texts::ENTER_NAME);
        ui.name("EDITBOX", name);
        if ui.pressed("BTN_OK") || ui.pressed("EDITBOX") {
            ui.close_with(Answer::Text(self.name.clone()));
        } else if ui.goes_back("BTN_CANCEL") {
            ui.close_with(Answer::No);
        }
    }
}
