use ke_frame::{Command, ItemCommand, ItemView, SwoopFitting, SwoopPart, SwoopSlot, SwoopWorkshopView, VisitView};

use super::leaves;
use crate::{Adjust, ItemState, Look, Row, RowLook, Screen, Sound, Ui, item};

/// K2: the workshop where the swoop gets better parts (K2 0x008db630).
///
/// Nothing happens before the player assembles the swoop, so he can look at everything first.
#[derive(Debug, Default)]
pub struct SwoopWorkshop {
    places: [Place; 3],
    /// The place that is explained.
    slot: Option<usize>,
    /// Whether he chooses a part for it.
    is_choosing: bool,
    /// What is said about the part that he looked at last.
    description: String,
}

/// What the player has done with a place.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// The part that is there, by its place in `SwoopSlot::parts`.
    fitted: Option<usize>,
    /// The row of the last one that was there.
    row: u8,
}

/// The controls of the places, what they are called, and their pictures while they are empty (K2 0x009a8608).
const SLOTS: [(&str, &str, u32, &str); 3] = [
    ("BTN_UPGRADE31", "LBL_UPGRADE31", 48553, "i_powerc"),
    ("BTN_UPGRADE32", "LBL_UPGRADE32", 48554, "i_colorc"),
    ("BTN_UPGRADE33", "LBL_UPGRADE33", 48555, "i_powerc"),
];

const PARTS: &str = "LB_ITEMS";
const DESCRIPTION: &str = "LB_DESC";
const ASSEMBLE: &str = "BTN_ASSEMBLE";
const NAME: &str = "LBL_SLOTNAME";
const LEVEL: &str = "LBL_PROPERTY";

/// Nothing, as a choice, and its picture. Then what is said about a part without a description.
const NOTHING: u32 = 363;
const NOTHING_ICON: &str = "inone";
const NO_DESCRIPTION: u32 = 32172;

fn workshop<'a>(ui: &Ui<'a>) -> Option<&'a SwoopWorkshopView> {
    match ui.game.visit.as_deref()? {
        VisitView::SwoopWorkshop(workshop) => Some(workshop),
        _ => None,
    }
}

impl SwoopWorkshop {
    /// How many the party has left of a part for a place.
    fn left(&self, slot: usize, view: &SwoopSlot, number: usize) -> usize {
        let before = usize::from(view.built_in == Some(number));
        let now = usize::from(self.places[slot].fitted == Some(number));
        (view.parts[number].item.count as usize + before).saturating_sub(now)
    }

    /// Shows the places, and explains the one that the player is at (K2 0x008dddd0, 0x008de2e0).
    fn show_places(&mut self, ui: &mut Ui, view: &SwoopWorkshopView) {
        for (number, ((button, picture, name, icon), slot)) in SLOTS.into_iter().zip(&view.slots).enumerate() {
            if ui.entered() == Some(button) {
                self.slot = Some(number);
            }
            let name = ui.string(name);
            match self.places[number].fitted.and_then(|part| slot.parts.get(part)) {
                Some(part) => {
                    ui.picture(picture, &part.item.icon);
                    let part = ui.words(&part.item.name);
                    ui.name(button, format!("{name}: {part}"));
                }
                None => {
                    ui.picture(picture, icon);
                    ui.name(button, name);
                }
            }
            if slot.is_dim {
                ui.alpha(picture, 0.25);
            }
            if ui.pressed(button) {
                (self.slot, self.is_choosing) = (Some(number), true);
            }
        }
        if ui.entered() == Some(ASSEMBLE) {
            self.slot = None;
        }
        let part = self.slot.and_then(|slot| view.slots[slot].parts.get(self.places[slot].fitted?));
        let (name, level) = match (part, self.slot) {
            (Some(SwoopPart { item, level, words, .. }), _) => {
                (ui.words(&item.name), format!("{} {level}", ui.string(*words)))
            }
            (None, Some(slot)) => (ui.string(SLOTS[slot].2), String::new()),
            (None, None) => ("".into(), String::new()),
        };
        ui.text(NAME, name);
        ui.text(LEVEL, level);
    }

    /// Lets the player choose: nothing, what is there now, or something else that the party has (K2 0x008dea60, 0x008ddf20).
    fn show_choice(&mut self, ui: &mut Ui, slot: usize, view: &SwoopSlot) {
        let fitted = self.places[slot].fitted;
        let others = (0..view.parts.len()).filter(|part| Some(*part) != fitted && self.left(slot, view, *part) > 0);
        let choices: Vec<Option<usize>> = [None].into_iter().chain(fitted.map(Some)).chain(others.map(Some)).collect();
        let row = |ui: &mut Ui, choice: &Option<usize>| match choice {
            Some(part) => {
                let count = if *choice == fitted { 1 } else { self.left(slot, view, *part) as u32 };
                item::row(ui, &ItemView { count, ..view.parts[*part].item.clone() }, ItemState::Usual)
            }
            None => {
                let look = RowLook::Item { icon: NOTHING_ICON.into(), count: 1, state: ItemState::Usual };
                Row::new(&*ui.string(NOTHING)).looking(look)
            }
        };
        let rows: Vec<Row> = choices.iter().map(|choice| row(ui, choice)).collect();
        let pressed = ui.list(PARTS, &rows);
        if let Some(choice) = ui.chosen(PARTS).and_then(|row| choices.get(row)) {
            let words = choice.map(|part| ui.words(&view.parts[part].item.description));
            let words = words.map(|words| if words.is_empty() { ui.string(NO_DESCRIPTION) } else { words });
            self.description = words.map(|words| words.to_string()).unwrap_or_default();
        }
        if let Some(choice) = pressed.and_then(|row| choices.get(row)) {
            let row = choice.map_or(self.places[slot].row, |part| view.parts[part].row);
            self.places[slot] = Place { fitted: *choice, row };
            self.end_choice(ui, slot);
        }
    }

    fn end_choice(&mut self, ui: &mut Ui, slot: usize) {
        self.is_choosing = false;
        ui.activate(SLOTS[slot].0);
    }
}

impl Screen for SwoopWorkshop {
    fn look(&self) -> Look {
        Look {
            layout: "swoopup",
            first: ASSEMBLE,
            // What the panel has from the one for lightsabers, and what the original keeps hidden or empty.
            unused: &[
                "LBL_UPGRADE41",
                "LBL_UPGRADE42",
                "LBL_UPGRADE43",
                "LBL_UPGRADE44",
                "BTN_UPGRADE34",
                "BTN_UPGRADE35",
                "BTN_UPGRADE36",
                "LBL_LSSLOTNAME",
                "LB_DESC_LS",
                "LBL_DESCBG_LS",
                "3D_MODEL",
                "3D_MODEL_LS",
                "LBL_UPGRADES",
                "LBL_UPGRADE_COUNT",
            ],
            fleeting: &[ASSEMBLE, "BTN_BACK"],
            backdrop: Some("back"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.press_sound(ASSEMBLE, Sound::UPGRADE);
        for tag in [NAME, LEVEL, PARTS] {
            layout.usual_frame(tag);
        }
        for (button, ..) in SLOTS {
            layout.pulse_filling(button);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(view) = workshop(ui) else { return ui.close() };
        if ui.is_first {
            for (place, slot) in self.places.iter_mut().zip(&view.slots) {
                let row = slot.built_in.map_or(0, |part| slot.parts[part].row);
                *place = Place { fitted: slot.built_in, row };
            }
        }
        if let Some(slot) = self.slot.filter(|_| self.is_choosing) {
            for tag in [NAME, LEVEL, ASSEMBLE].into_iter().chain(SLOTS.into_iter().flat_map(|slot| [slot.0, slot.1])) {
                ui.hide(tag);
            }
            self.show_choice(ui, slot, &view.slots[slot]);
            ui.description(DESCRIPTION, self.description.as_str());
            if leaves(ui, Some("BTN_BACK")) {
                self.end_choice(ui, slot);
            }
            return;
        }
        ui.hide(PARTS);
        self.show_places(ui, view);
        ui.description(DESCRIPTION, self.description.as_str());
        if self.is_choosing {
            ui.activate(PARTS);
            ui.choose(PARTS, 0);
        }
        if ui.pressed(ASSEMBLE) {
            let parts = self.places.map(|Place { fitted, row }| SwoopFitting { row, is_in: fitted.is_some() });
            ui.command(Command::Item(ItemCommand::UpgradeSwoop(parts)));
        } else if leaves(ui, Some("BTN_BACK")) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }
}
