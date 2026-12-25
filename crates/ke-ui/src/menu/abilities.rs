use ke_formats::Game;
use ke_frame::{PersonView, PowerView, SkillView};

use super::people::{self, People};
use super::{Page, bar, lessons};
use crate::{AbilityState, About, Adjust, Learned, Look, Row, RowLook, Screen, Ui, color};

/// Skills, powers and feats (K1 0x006adda0, K2 0x008a25c0).
#[derive(Debug, Default)]
pub struct Abilities {
    people: People,
    /// What is shown, which changes with the person: not everybody has powers.
    shown: Option<Kind>,
    /// The row and the ability in it that are chosen among the skills, the powers and the feats.
    chosen: [(usize, usize); 3],
}

/// What the page can show, in the order in which K1 numbers it, which is that of [`TABS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Skills,
    Powers,
    Feats,
}

const TABS: [(&str, Kind); 3] =
    [("BTN_SKILLS", Kind::Skills), ("BTN_POWERS", Kind::Powers), ("BTN_FEATS", Kind::Feats)];

const LIST: &str = "LB_ABILITY";

/// The numbers of a skill or a power, each with its name.
const NUMBERS: [[&str; 2]; 3] =
    [["LBL_SKILLRANK", "LBL_RANKVAL"], ["LBL_BONUS", "LBL_BONUSVAL"], ["LBL_TOTAL", "LBL_TOTALVAL"]];

/// Texts by their places in the table of all texts.
mod texts {
    pub const RANK: u32 = 1579;
    pub const BONUS: u32 = 32129;
    pub const TOTAL_RANK: u32 = 41904;
    pub const BASE_COST: u32 = 37655;
    pub const DARK_SIDE: u32 = 41890;
    pub const LIGHT_SIDE: u32 = 41891;
    pub const ADJUSTMENT: u32 = 47888;
    pub const COST: u32 = 41905;
}

/// Shows three numbers with their names. The second is an extra: green where it helps and red where it hurts.
fn show_numbers(ui: &mut Ui, names: [String; 3], values: [i32; 3], helps: i32) {
    for ([label, number], (name, value)) in NUMBERS.into_iter().zip(names.into_iter().zip(values)) {
        ui.text(label, name);
        ui.text(number, value.to_string());
    }
    if values[1] > 0 {
        ui.text("LBL_BONUSVAL", format!("+{}", values[1]));
    }
    ui.color(
        "LBL_BONUSVAL",
        match helps {
            1.. => color::OWNED,
            0 => color::PLAIN,
            _ => color::REFUSED,
        },
    );
}

/// K1 0x006ad180.
fn show_skill(ui: &mut Ui, skill: SkillView) {
    let names = [texts::RANK, texts::BONUS, texts::TOTAL_RANK].map(|text| ui.string(text).to_string());
    show_numbers(ui, names, [skill.rank, skill.bonus, skill.rank + skill.bonus], skill.bonus);
}

/// K1 0x006acce0, K2 0x008a49d0.
fn show_power(ui: &mut Ui, person: &PersonView, power: PowerView) {
    let [cost, adjustment, total] =
        [texts::BASE_COST, texts::ADJUSTMENT, texts::COST].map(|text| ui.string(text).to_string());
    let side = match person.alignment / 10 {
        0..5 => Some(texts::DARK_SIDE),
        5 => None,
        _ => Some(texts::LIGHT_SIDE),
    };
    // Without an adjustment the side isn't named, and K2 never does so.
    let side = side.filter(|_| power.surcharge != 0 && ui.game() == Game::K1).map(|side| ui.string(side));
    let adjustment = side.map_or(adjustment.clone(), |side| format!("{side} {adjustment}"));
    let values = [power.cost, power.surcharge, power.cost + power.surcharge];
    show_numbers(ui, [cost, adjustment, total], values, -power.surcharge);
    if power.is_secret {
        for [_, number] in NUMBERS {
            ui.text(number, "--");
        }
        ui.color("LBL_BONUSVAL", color::PLAIN);
    }
}

/// What the player may know of a power.
fn learned(power: &PowerView) -> Learned {
    if power.is_secret { Learned::Secret } else { Learned::Power(power.power) }
}

fn uses_the_force(person: &PersonView) -> bool {
    person.force_points.is_some()
}

impl Abilities {
    /// What is shown for a person: what the player looked at last, if this one has it (K1 0x006adb00).
    fn kind(ui: &Ui, person: &PersonView) -> Kind {
        match TABS[ui.habits.abilities].1 {
            Kind::Powers if !uses_the_force(person) => Kind::Skills,
            kind => kind,
        }
    }

    /// Fills the list, and shows the numbers of what is chosen in it. Returns what that is.
    fn show_list(&mut self, ui: &mut Ui, person: &PersonView, kind: Kind, is_fresh: bool) -> Option<About> {
        let rows: Vec<Row> = match kind {
            Kind::Skills => (0..person.skills.len())
                .map(|row| {
                    let About { name, icon, .. } = ui.about(Learned::Skill(row as u16));
                    Row::new(&*name).looking(RowLook::Skill(icon))
                })
                .collect(),
            Kind::Powers => {
                let known = |view: &PowerView| (learned(view), AbilityState::Plain);
                person.powers.iter().map(|chain| ui.chain(chain.iter().map(known))).collect()
            }
            Kind::Feats => {
                let known = |feat: &u16| (Learned::Feat(*feat), AbilityState::Plain);
                person.feats.iter().map(|chain| ui.chain(chain.iter().map(known))).collect()
            }
        };
        ui.list(LIST, &rows);
        let remembered = &mut self.chosen[kind as usize];
        if is_fresh {
            ui.choose(LIST, remembered.0);
            ui.choose_column(LIST, remembered.1);
        }
        let (row, column) = (ui.chosen(LIST)?, ui.column(LIST));
        *remembered = (row, column);
        let chosen = match kind {
            Kind::Skills => {
                show_skill(ui, *person.skills.get(row)?);
                Learned::Skill(row as u16)
            }
            Kind::Powers => {
                let view = *person.powers.get(row)?.get(column)?;
                show_power(ui, person, view);
                learned(&view)
            }
            Kind::Feats => Learned::Feat(*person.feats.get(row)?.get(column)?),
        };
        Some(ui.about(chosen))
    }
}

impl Screen for Abilities {
    fn look(&self) -> Look {
        Look {
            first: LIST,
            fleeting: &["BTN_SKILLS", "BTN_POWERS", "BTN_FEATS", "BTN_EXIT"],
            takes_tab: true,
            ..bar::look("abilities")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        people::adjust(layout);
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let mut is_fresh = self.people.choose(ui);
        if is_fresh {
            self.chosen = Default::default();
        }
        for (number, (tag, _)) in TABS.into_iter().enumerate() {
            if ui.pressed(tag) {
                ui.habits.abilities = number;
                is_fresh = true;
            }
        }
        if let Some(person) = self.people.person(ui) {
            let kind = Self::kind(ui, person);
            is_fresh |= self.shown.replace(kind) != Some(kind);
            if is_fresh {
                ui.activate(LIST);
                ui.teach(match kind {
                    Kind::Skills => lessons::SKILLS,
                    Kind::Powers => lessons::POWERS,
                    Kind::Feats => lessons::FEATS,
                });
            }
            if !uses_the_force(person) {
                ui.hide("BTN_POWERS");
            }
            if let Some((tag, _)) = TABS.into_iter().find(|(_, tab)| *tab == kind) {
                ui.color(tag, color::LIT);
            }
            if ui.has("LBL_PORTRAIT") {
                ui.picture("LBL_PORTRAIT", &person.portrait);
            }
            let about = self.show_list(ui, person, kind, is_fresh);
            if kind == Kind::Feats || about.is_none() {
                for tag in NUMBERS.as_flattened() {
                    ui.hide(tag);
                }
                ui.hide("LBL_INFOBG");
            }
            let (name, text) = about.map(|about| (about.name, about.description)).unwrap_or_default();
            // K2 has a larger box for feats, which have no numbers.
            let (shown, other) =
                if kind == Kind::Feats { ("LB_DESC_FEATS", "LB_DESC") } else { ("LB_DESC", "LB_DESC_FEATS") };
            if ui.has("LB_DESC_FEATS") {
                ui.description(shown, &*text);
                ui.hide(other);
            } else {
                ui.description("LB_DESC", &*text);
            }
            ui.text("LBL_NAME", name);
        }
        if !bar::run(ui, Page::Abilities) {
            bar::leave(ui, "BTN_EXIT");
        }
    }
}
