use ke_frame::{BenchItem, BenchKind, ObjectId};

use super::assembly::{Assembly, NOTHING, button, picture};
use super::leaves;
use super::workbench::bench;
use crate::{Adjust, Answer, Look, Screen, Sound, Ui, item};

/// The slots of an item on the workbench, and what goes into them (K1 0x006c6b60).
#[derive(Debug)]
pub(super) struct Upgrade(Assembly);

/// The controls of slots are named by these numbers.
const NUMBERS: [&str; 7] = ["31", "32", "33", "41", "42", "43", "44"];

/// What is only there for lightsabers, and what is only there for all others.
const OF_LIGHTSABERS: [&str; 4] = ["3D_MODEL_LS", "LBL_LSSLOTNAME", "LBL_DESCBG_LS", "LB_DESC_LS"];
const OF_OTHERS: [&str; 7] =
    ["3D_MODEL", "LBL_SLOTNAME", "LBL_UPGRADES", "LBL_UPGRADE_COUNT", "LBL_PROPERTY", "LBL_DESCBG", "LB_DESC"];

const CRYSTALS: &str = "LB_ITEMS";

/// Nothing is told about a crystal.
const NO_DESCRIPTION: u32 = 32172;
/// The one who wears the item can't wear it any more with this upgrade.
const REALLY_UNFIT: u32 = 42489;

/// The slots of a kind of items: the numbers of their controls, what they are called, and their pictures while they are
/// empty (K1 0x00756fb0).
fn slots(kind: BenchKind) -> &'static [(&'static str, u32, &'static str)] {
    match kind {
        BenchKind::Lightsaber => &[("31", 36977, "i_powerc"), ("32", 36978, "i_colorc"), ("33", 36977, "i_powerc")],
        BenchKind::Ranged => {
            &[("41", 32487, "i_scope"), ("42", 32488, "i_energy"), ("43", 32489, "i_beam"), ("44", 32490, "i_hair")]
        }
        BenchKind::Melee => &[("31", 32493, "i_vcell"), ("32", 32494, "i_durasteel"), ("33", 32495, "i_imp_eng")],
        BenchKind::Armor => &[("42", 32491, "i_armorrein"), ("43", 32492, "i_armorrein")],
    }
}

impl Upgrade {
    pub(super) fn of(item: ObjectId) -> Self {
        Self(Assembly::of(item))
    }

    /// Shows the slots and the item, and lets the player fill them (K1 0x006c3aa0, 0x006c3c30, 0x006c6500).
    fn show_slots(&mut self, ui: &mut Ui, item: &BenchItem) {
        let is_saber = item.kind == BenchKind::Lightsaber;
        if self.0.show_slots(ui, item, slots(item.kind), !is_saber).is_some() {
            self.press(ui, item);
        }

        let slot = self.0.slot;
        let name = slots(item.kind).get(slot).map_or(NOTHING, |(_, name, _)| *name);
        let name = match self.0.part(item, slot).filter(|_| is_saber) {
            Some(part) => ui.words(&part.item.name),
            None => ui.string(name),
        };
        let whole = self.0.whole(item);
        let text = item::text(ui, &whole);
        let stage = self.0.stage(ui, item, &whole);
        if is_saber {
            ui.text("LBL_LSSLOTNAME", name);
            ui.description("LB_DESC_LS", text);
            ui.stage("3D_MODEL_LS", stage);
            return;
        }
        ui.text("LBL_SLOTNAME", name);
        ui.description("LB_DESC", text);
        ui.stage("3D_MODEL", stage);
        let part = item.slots.get(slot).and_then(|slot| slot.parts.first());
        let count = part.map_or(0, |part| self.0.left(item, slot, part));
        ui.text("LBL_UPGRADE_COUNT", count.to_string());
        let property = part.map_or_else(String::new, |part| item::properties(ui, &part.properties));
        ui.text("LBL_PROPERTY", property);
    }

    /// The player presses the slot: he puts the only upgrade for it in or takes it out, or gets to choose a crystal.
    fn press(&mut self, ui: &mut Ui, item: &BenchItem) {
        let slot = self.0.slot;
        if item.kind == BenchKind::Lightsaber {
            self.0.is_choosing = true;
        } else if self.0.part(item, slot).is_some() {
            self.0.fitted[slot] = None;
        } else if let Some(part) = item.slots[slot].parts.first()
            && self.0.left(item, slot, part) > 0
        {
            if part.unfits_wearer && item.wearer.is_some() {
                let question = ui.string(REALLY_UNFIT);
                ui.ask(question);
            } else {
                self.0.fitted[slot] = Some(0);
            }
        }
    }

    /// Lets the player choose a crystal (K1 0x006c6500, 0x006c5370, 0x006c5510).
    fn show_crystals(&mut self, ui: &mut Ui, item: &BenchItem) {
        let (choices, rows) = self.0.choices(ui, item);
        let parts = &item.slots[self.0.slot].parts;
        let pressed = ui.list(CRYSTALS, &rows);
        let chosen = ui.chosen(CRYSTALS).and_then(|row| parts.get((*choices.get(row)?)?));
        let mut text = String::new();
        if let Some(part) = chosen {
            if !self.0.is_color(item) {
                text = item::properties(ui, &part.properties);
            }
            let words = ui.words(&part.item.description);
            text += &if words.is_empty() { ui.string(NO_DESCRIPTION) } else { words };
        }
        ui.description("LB_DESC_LS", text);
        if let Some(choice) = pressed.and_then(|row| choices.get(row)) {
            let slot = self.0.slot;
            self.0.fitted[slot] = *choice;
            self.end_choice(ui, item);
        }
    }

    fn end_choice(&mut self, ui: &mut Ui, item: &BenchItem) {
        self.0.is_choosing = false;
        ui.activate(&button(slots(item.kind)[self.0.slot].0));
    }
}

impl Screen for Upgrade {
    fn look(&self) -> Look {
        Look {
            layout: "upgrade",
            fleeting: &["BTN_ASSEMBLE", "BTN_BACK"],
            backdrop: Some("back"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.rows_like("LB_DESC", "LB_DESC_LS");
        layout.press_sound("BTN_ASSEMBLE", Sound::UPGRADE);
        for tag in ["LBL_SLOTNAME", "LBL_LSSLOTNAME", "LBL_UPGRADES", "LBL_UPGRADE_COUNT", "LBL_PROPERTY", CRYSTALS] {
            layout.usual_frame(tag);
        }
        for number in NUMBERS {
            layout.pulse_filling(&button(number));
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(bench) = bench(ui) else { return ui.close() };
        let Some(item) = bench.items.iter().find(|item| item.item.object == self.0.item) else { return ui.close() };
        let is_saber = item.kind == BenchKind::Lightsaber;
        if ui.is_first {
            self.0.begin(item);
            ui.activate(&button(slots(item.kind)[0].0));
        }
        if ui.answer() == Some(Answer::Yes) {
            let slot = self.0.slot;
            self.0.fitted[slot] = Some(0);
        }

        // K1 0x006c2f80.
        for tag in if is_saber { &OF_OTHERS[..] } else { &OF_LIGHTSABERS } {
            ui.hide(tag);
        }
        for number in NUMBERS {
            if self.0.is_choosing || slots(item.kind).iter().all(|(tag, ..)| *tag != number) {
                ui.hide(&button(number));
                ui.hide(&picture(number));
            }
        }
        if self.0.is_choosing {
            for tag in ["3D_MODEL_LS", "LBL_LSSLOTNAME", "BTN_ASSEMBLE"] {
                ui.hide(tag);
            }
            self.show_crystals(ui, item);
            if leaves(ui, Some("BTN_BACK")) {
                self.end_choice(ui, item);
            }
            return;
        }
        ui.hide(CRYSTALS);
        self.show_slots(ui, item);
        if self.0.is_choosing {
            ui.activate(CRYSTALS);
            ui.choose(CRYSTALS, 0);
        }
        let is_assembled = ui.pressed("BTN_ASSEMBLE");
        if is_assembled || leaves(ui, Some("BTN_BACK")) {
            self.0.end(ui, bench, item, is_assembled);
        }
    }
}
