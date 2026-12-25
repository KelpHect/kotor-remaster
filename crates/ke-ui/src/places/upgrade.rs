use ke_frame::{
    BenchItem, BenchKind, BenchPart, Command, ItemCommand, ItemView, ObjectId, Stage, StageCamera, StageClip,
    StageHook, StageModel,
};

use super::leaves;
use super::workbench::{bench, with_upgrades};
use crate::{Adjust, Answer, ItemState, Look, Row, RowLook, Screen, Sound, Ui, item};

/// The slots of an item on the workbench, and what goes into them (K1 0x006c6b60).
///
/// Nothing happens before the player assembles the item, so he can look at all upgrades first.
#[derive(Debug)]
pub(super) struct Upgrade {
    item: ObjectId,
    /// What he has put into each slot, by its place in `BenchSlot::parts`.
    fitted: Vec<Option<usize>>,
    /// The slot that is explained.
    slot: usize,
    /// Whether he chooses a crystal for that slot of a lightsaber.
    is_choosing: bool,
    /// For how long the item has been turning on its stage, in seconds.
    seconds: f32,
}

/// The controls of slots are named by these numbers.
const NUMBERS: [&str; 7] = ["31", "32", "33", "41", "42", "43", "44"];

/// What is only there for lightsabers, and what is only there for all others.
const OF_LIGHTSABERS: [&str; 4] = ["3D_MODEL_LS", "LBL_LSSLOTNAME", "LBL_DESCBG_LS", "LB_DESC_LS"];
const OF_OTHERS: [&str; 7] =
    ["3D_MODEL", "LBL_SLOTNAME", "LBL_UPGRADES", "LBL_UPGRADE_COUNT", "LBL_PROPERTY", "LBL_DESCBG", "LB_DESC"];

const CRYSTALS: &str = "LB_ITEMS";

/// The slot of a lightsaber for the crystal that gives it its color. The other two are for power.
const COLOR: usize = 1;

/// Nothing, as a choice for a slot, and its picture.
const NOTHING: u32 = 363;
const NOTHING_ICON: &str = "inone";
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

fn button(number: &str) -> String {
    format!("BTN_UPGRADE{number}")
}

impl Upgrade {
    pub(super) fn of(item: ObjectId) -> Self {
        Self { item, fitted: Vec::new(), slot: 0, is_choosing: false, seconds: 0.0 }
    }

    /// The upgrade that is in a slot now.
    fn part<'a>(&self, item: &'a BenchItem, slot: usize) -> Option<&'a BenchPart> {
        let fitted = self.fitted.get(slot).copied().flatten();
        item.slots.get(slot)?.parts.get(fitted?)
    }

    /// How many the party has left of an upgrade for a slot.
    fn left(&self, item: &BenchItem, slot: usize, part: &BenchPart) -> usize {
        let is_color = |slot| item.kind == BenchKind::Lightsaber && slot == COLOR;
        // The same crystal fits into both slots for power.
        let alike = || (0..item.slots.len()).filter(|other| is_color(*other) == is_color(slot));
        let is_same = |other: Option<&BenchPart>| other.is_some_and(|other| other.row == part.row);
        let built_in = |slot: usize| item.slots[slot].built_in.and_then(|place| item.slots[slot].parts.get(place));
        let before = alike().filter(|slot| is_same(built_in(*slot))).count();
        let now = alike().filter(|slot| is_same(self.part(item, *slot))).count();
        (part.item.count as usize + before).saturating_sub(now)
    }

    /// Shows the slots and the item, and lets the player fill them (K1 0x006c3aa0, 0x006c3c30, 0x006c6500).
    fn show_slots(&mut self, ui: &mut Ui, item: &BenchItem) {
        let is_saber = item.kind == BenchKind::Lightsaber;
        let mut pressed = None;
        for (number, (slot, (tag, name, icon))) in item.slots.iter().zip(slots(item.kind)).enumerate() {
            let button = button(tag);
            if ui.entered() == Some(&button) {
                self.slot = number;
            }
            if ui.pressed(&button) {
                pressed = Some(number);
            }
            let picture = format!("LBL_UPGRADE{tag}");
            let mut name = ui.string(*name).to_string();
            if let Some(part) = self.part(item, number) {
                ui.picture(&picture, &part.item.icon);
                name = format!("{name}: {}", ui.words(&part.item.name));
            } else {
                ui.picture(&picture, icon);
                // K1 0x006c4d70.
                if !is_saber && slot.parts.iter().all(|part| self.left(item, number, part) == 0) {
                    ui.alpha(&picture, 0.25);
                }
            }
            ui.name(&button, name);
        }
        if let Some(number) = pressed {
            self.slot = number;
            self.press(ui, item);
        }

        let name = slots(item.kind).get(self.slot).map_or(NOTHING, |(_, name, _)| *name);
        let name = match self.part(item, self.slot).filter(|_| is_saber) {
            Some(part) => ui.words(&part.item.name),
            None => ui.string(name),
        };
        let whole = with_upgrades(item, &self.fitted);
        let text = item::text(ui, &whole);
        let stage = self.stage(ui, item, &whole);
        if is_saber {
            ui.text("LBL_LSSLOTNAME", name);
            ui.description("LB_DESC_LS", text);
            ui.stage("3D_MODEL_LS", stage);
            return;
        }
        ui.text("LBL_SLOTNAME", name);
        ui.description("LB_DESC", text);
        ui.stage("3D_MODEL", stage);
        let part = item.slots.get(self.slot).and_then(|slot| slot.parts.first());
        let count = part.map_or(0, |part| self.left(item, self.slot, part));
        ui.text("LBL_UPGRADE_COUNT", count.to_string());
        let property = part.map_or_else(String::new, |part| item::properties(ui, &part.properties));
        ui.text("LBL_PROPERTY", property);
    }

    /// The player presses the slot: he puts the only upgrade for it in or takes it out, or gets to choose a crystal.
    fn press(&mut self, ui: &mut Ui, item: &BenchItem) {
        if item.kind == BenchKind::Lightsaber {
            self.is_choosing = true;
        } else if self.part(item, self.slot).is_some() {
            self.fitted[self.slot] = None;
        } else if let Some(part) = item.slots[self.slot].parts.first()
            && self.left(item, self.slot, part) > 0
        {
            if part.unfits_wearer && item.wearer.is_some() {
                let question = ui.string(REALLY_UNFIT);
                ui.ask(question);
            } else {
                self.fitted[self.slot] = Some(0);
            }
        }
    }

    /// The crystals for the slot: none, where a slot can be empty, then the one that is in it, and then all others that the
    /// party has and that aren't in the lightsaber yet.
    fn choices(&self, item: &BenchItem) -> Vec<Option<usize>> {
        let current = self.fitted[self.slot];
        let is_used = |part: &BenchPart| {
            let others = if self.slot == COLOR { [COLOR; 2] } else { [0, 2] };
            others.iter().any(|slot| self.part(item, *slot).is_some_and(|other| other.row == part.row))
        };
        let mut choices = if self.slot == COLOR { vec![] } else { vec![None] };
        choices.extend(current.map(Some));
        let parts = item.slots[self.slot].parts.iter().enumerate();
        let free = parts.filter(|(_, part)| self.left(item, self.slot, part) > 0 && !is_used(part));
        choices.extend(free.map(|(number, _)| Some(number)));
        choices
    }

    /// Lets the player choose a crystal (K1 0x006c6500, 0x006c5370, 0x006c5510).
    fn show_crystals(&mut self, ui: &mut Ui, item: &BenchItem) {
        let choices = self.choices(item);
        let parts = &item.slots[self.slot].parts;
        let mut rows = Vec::new();
        for choice in &choices {
            rows.push(match choice.and_then(|part| parts.get(part)) {
                Some(part) => {
                    let count = self.left(item, self.slot, part).max(1) as u32;
                    let one = if *choice == self.fitted[self.slot] { 1 } else { count };
                    item::row(ui, &ItemView { count: one, ..part.item.clone() }, ItemState::Usual)
                }
                None => {
                    let look = RowLook::Item { icon: NOTHING_ICON.into(), count: 1, state: ItemState::Usual };
                    Row::new(&*ui.string(NOTHING)).looking(look)
                }
            });
        }
        let pressed = ui.list(CRYSTALS, &rows);
        let chosen = ui.chosen(CRYSTALS).and_then(|row| parts.get((*choices.get(row)?)?));
        let mut text = String::new();
        if let Some(part) = chosen {
            if self.slot != COLOR {
                text = item::properties(ui, &part.properties);
            }
            let words = ui.words(&part.item.description);
            text += &if words.is_empty() { ui.string(NO_DESCRIPTION) } else { words };
        }
        ui.description("LB_DESC_LS", text);
        if let Some(choice) = pressed.and_then(|row| choices.get(row)) {
            self.fitted[self.slot] = *choice;
            self.end_choice(ui, item);
        }
    }

    fn end_choice(&mut self, ui: &mut Ui, item: &BenchItem) {
        self.is_choosing = false;
        ui.activate(&button(slots(item.kind)[self.slot].0));
    }

    /// The item on its stage, whose model has a hook with its own camera for every type of item (K1 0x006c3630).
    fn stage(&mut self, ui: &mut Ui, item: &BenchItem, whole: &ItemView) -> Stage {
        self.seconds += ui.seconds;
        let base = whole.base;
        let number = |ui: &mut Ui, column: &str| {
            let table = ui.table("baseitems")?;
            table.int(base.into(), table.column(column))
        };
        let kind = number(ui, "itemtype").unwrap_or(0);
        // The stun baton and the carbine have hooks of their own.
        let is_odd = matches!(base, 1 | 20);
        let hook = if is_odd { format!("{kind}a") } else { kind.to_string() };
        let clip = |name: &str| StageClip { name: name.into(), seconds: self.seconds, looping: true, follows: false };

        let mut clips = Vec::new();
        if number(ui, "powereditem").unwrap_or(0) != 0 {
            clips.push(clip("powered"));
        }
        if item.kind == BenchKind::Armor {
            clips.push(clip("neutral"));
        }
        let parts = item.slots.iter().enumerate().filter_map(|(slot, _)| self.part(item, slot));
        let result = parts.into_iter().find_map(|part| part.result.as_ref());
        let model = result.map_or(item.model, |result| result.model).to_string();
        let mut shown = StageModel { model, texture: item.texture, clips, ..StageModel::default() };
        if is_odd || (3..=5).contains(&kind) {
            shown.stands_on = Some(StageHook { model: 0, node: format!("rotatehook{hook}") });
        } else {
            // K1 0x006c33a0.
            shown.turn = -70.0 * self.seconds % 360.0;
        }
        let light = StageModel { model: "upgitem_light".into(), clips: vec![clip("rotate")], ..StageModel::default() };
        let camera = StageCamera {
            node: format!("camerahook{hook}"),
            field_of_view: f32::from_bits(0x41b5_ced9),
            ..StageCamera::default()
        };
        Stage { models: vec![light, shown], camera }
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
        let Some(item) = bench.items.iter().find(|item| item.item.object == self.item) else { return ui.close() };
        let is_saber = item.kind == BenchKind::Lightsaber;
        if ui.is_first {
            self.fitted = item.slots.iter().map(|slot| slot.built_in).collect();
            ui.activate(&button(slots(item.kind)[0].0));
        }
        if ui.answer() == Some(Answer::Yes) {
            self.fitted[self.slot] = Some(0);
        }

        // K1 0x006c2f80.
        for tag in if is_saber { &OF_OTHERS[..] } else { &OF_LIGHTSABERS } {
            ui.hide(tag);
        }
        for number in NUMBERS {
            if self.is_choosing || slots(item.kind).iter().all(|(tag, ..)| *tag != number) {
                ui.hide(&button(number));
                ui.hide(&format!("LBL_UPGRADE{number}"));
            }
        }
        if self.is_choosing {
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
        if self.is_choosing {
            ui.activate(CRYSTALS);
            ui.choose(CRYSTALS, 0);
        }
        let is_assembled = ui.pressed("BTN_ASSEMBLE");
        if !is_assembled && !leaves(ui, Some("BTN_BACK")) {
            return;
        }
        let is_new = item.slots.iter().map(|slot| slot.built_in).ne(self.fitted.iter().copied());
        if is_assembled && is_new {
            let parts = (0..self.fitted.len()).map(|slot| self.part(item, slot).map(|part| part.row)).collect();
            ui.command(Command::Item(ItemCommand::Upgrade { item: self.item, parts }));
        } else if bench.only.is_some() {
            ui.command(Command::Item(ItemCommand::Close));
        }
        // When a script has put the item here, the game closes the whole bench (K1 0x006c5e90).
        if bench.only.is_none() {
            ui.close();
        }
    }
}
