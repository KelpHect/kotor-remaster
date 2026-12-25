use std::cmp::Reverse;
use std::time::{Duration, UNIX_EPOCH};

use ke_frame::{Activity, ProgramCommand, SaveView};
use ke_log::Utc;

use crate::{
    Adjust, Answer, Both, Color, Direction, Look, PadButton, Row, RowHeight, RowLook, Screen, Sound, Ui, color,
};

/// The list of saved games, to load one or to save the running game (K1 0x006cc680, K2 0x00850770).
#[derive(Debug)]
pub struct Saves {
    is_saving: bool,
    /// What the player was asked, until the answer is there.
    asked: Option<Asked>,
    /// The characters of K2, whose saves are listed one at a time: their names, and the number of the one on show.
    heroes: (Vec<String>, usize),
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
    use crate::Both;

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
    pub const QUICK_SAVE: Both<u32> = Both(47991, 48752);
    pub const PLAYED: Both<u32> = Both(48205, 48755);
    pub const NUMBERED: Both<u32> = Both(48519, 48753);
    pub const ENTER_NAME: Both<u32> = Both(49078, 1588);
    /// These are only in K2.
    pub const DATE: u32 = 49126;
    pub const NOTHING: u32 = 128_527;
}

impl Saves {
    /// To load one.
    pub fn to_load() -> Self {
        Self { is_saving: false, asked: None, heroes: Default::default() }
    }

    /// To save the running game.
    pub fn to_save() -> Self {
        Self { is_saving: true, asked: None, heroes: Default::default() }
    }

    /// The saves on the list. The quick and the automatic save can't be chosen to save into (K1 0x006cc160).
    fn shown<'v>(&mut self, ui: &mut Ui<'v>) -> Vec<&'v SaveView> {
        let saves = ui.program.saves.iter().filter(|save| !self.is_saving || save.number > 1);
        if ui.of_game(Both(true, false)) { saves.collect() } else { self.shown_in_k2(ui, saves.collect()) }
    }

    /// The saves of one character, the newest first, and those that don't say whose they are (K2 0x008519f0, 0x00852380).
    fn shown_in_k2<'v>(&mut self, ui: &mut Ui, mut saves: Vec<&'v SaveView>) -> Vec<&'v SaveView> {
        saves.sort_by_key(|save| Reverse(save.saved));
        let (heroes, shown) = &mut self.heroes;
        if ui.is_first {
            for save in saves.iter().filter(|save| !save.hero.is_empty()) {
                if !heroes.contains(&save.hero) {
                    heroes.push(save.hero.clone());
                }
            }
            if ui.program.activity == Activity::Playing {
                let own = &ui.game.menu.hero;
                *shown = heroes.iter().position(|hero| hero == own).unwrap_or_else(|| {
                    heroes.insert(0, own.clone());
                    0
                });
            }
        }
        let step = match ui.beyond(LIST) {
            Some(Direction::Left) => -1,
            Some(Direction::Right) => 1,
            _ if ui.pad_pressed(PadButton::LeftShoulder) => -1,
            _ if ui.pad_pressed(PadButton::RightShoulder) => 1,
            _ => 0,
        };
        if step != 0 {
            ui.play(Sound::CLICK);
        }
        let step = step + isize::from(ui.pressed("BTN_FILTER"));
        if step != 0 && !heroes.is_empty() {
            *shown = (*shown + heroes.len()).wrapping_add_signed(step) % heroes.len();
            ui.choose(LIST, 0);
        }
        let hero = heroes.get(*shown).cloned().unwrap_or_default();
        saves.retain(|save| hero.is_empty() || save.hero.is_empty() || save.hero == hero);
        ui.text("LBL_PCNAME", hero);
        saves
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

/// Hours and minutes.
fn played(seconds: u32) -> [String; 2] {
    [seconds / 3600, seconds / 60 % 60].map(|part| part.to_string())
}

/// The text of a save on the list (K1 0x006c9780).
fn title(ui: &mut Ui, save: &SaveView) -> String {
    let [hours, minutes] = played(save.played);
    let kind = match save.number {
        0 => texts::QUICK_SAVE,
        1 => texts::AUTO_SAVE.into(),
        number => {
            let number = (number - 1).to_string();
            return ui.phrase(texts::NUMBERED, &[&number, &hours, &minutes, &save.name]);
        }
    };
    format!("{}{}", ui.string(kind), ui.phrase(texts::PLAYED, &[&hours, &minutes]))
}

/// The same in K2, which says when it was saved (K2 0x00857090).
fn title_in_k2(ui: &mut Ui, save: &SaveView) -> String {
    let date = date(ui, save.saved);
    let title = match save.number {
        0 => format!("{}\n{date}", ui.string(texts::QUICK_SAVE)),
        1 => format!("{}\n{date}", ui.string(texts::AUTO_SAVE)),
        number => ui.phrase(texts::NUMBERED, &[&number.to_string(), &save.name, &date]),
    };
    if save.is_modded { format!("[Modded] {title}") } else { title }
}

/// A day and a time in the words of K2, whose program has the names of the months in it (K2 0x00858cc0).
fn date(ui: &mut Ui, seconds: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if seconds == 0 {
        return String::new();
    }
    let time = Utc(UNIX_EPOCH + Duration::from_secs(seconds)).to_string();
    let mut parts = time.split(['-', ' ', ':']);
    let mut next = || parts.next().unwrap_or_default();
    let (year, month, day, hour, minute, second) = (next(), next(), next(), next(), next(), next());
    let month = month.parse::<usize>().ok().and_then(|month| MONTHS.get(month.checked_sub(1)?)).unwrap_or(&"");
    ui.phrase(texts::DATE, &[month, day, year, hour, minute, second])
}

/// The color of the words that somebody has cheated: one that K2 has nowhere else (K2 0x00a7fe0c).
const CHEATED: Color = Both(color::LIT.0, color::LIT.0);

/// Shows what is known about a save, or that it would be a new one (K1 0x006c89d0, K2 0x00854a00).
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
            ui.color("LBL_SCREENSHOT", CHEATED);
        }
        Some(_) => {}
    }
    if ui.has("LBL_TIMEPLAYED") {
        let [hours, minutes] = played(save.map_or(0, |save| save.played));
        let played = ui.phrase(texts::PLAYED, &[&hours, &minutes]);
        ui.text("LBL_TIMEPLAYED", played);
    }
}

impl Screen for Saves {
    fn look(&self) -> Look {
        Look {
            layout: "saveload",
            first: LIST,
            fleeting: &["BTN_SAVELOAD", "BTN_BACK", "BTN_DELETE", "BTN_FILTER"],
            // The cloud of Steam.
            unused: &["CB_CLOUDSAVE"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let saves = self.shown(ui);
        if ui.program.saves.is_empty() && !self.is_saving {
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
        let height = RowHeight::Fixed(ui.of_game(Both(42, 36)));
        let row = |text: String| Row { height, ..Row::new(text).looking(RowLook::Framed) };
        // A new save comes first when saving.
        let first = usize::from(self.is_saving);
        let mut rows = Vec::with_capacity(saves.len() + first);
        if self.is_saving {
            rows.push(row(ui.string(texts::NEW_SLOT).to_string()));
        }
        let title: fn(&mut Ui, &SaveView) -> String = ui.of_game(Both(title, title_in_k2));
        for save in &saves {
            // A game that went on with other files than there are now.
            let color = save.is_modded.then_some(color::DISABLED);
            rows.push(Row { color, ..row(title(ui, save)) });
        }
        let pressed = ui.list(LIST, &rows).is_some();
        let save = ui.chosen(LIST).and_then(|row| saves.get(row.checked_sub(first)?).copied());

        show_details(ui, save);
        if rows.is_empty() {
            let nothing = ui.string(texts::NOTHING);
            ui.text("LBL_SCREENSHOT", nothing);
        }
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

/// Asks for the name of a save (K1 0x006cae70, K2 0x008586d0).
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
