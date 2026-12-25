use ke_formats::Game;
use ke_frame::{
    BenchItem, BenchKind, BenchPart, Command, ItemCommand, ItemView, ObjectId, Stage, StageCamera, StageClip,
    StageHook, StageModel, WorkbenchView,
};

use super::workbench::with_upgrades;
use crate::{Both, ItemState, Row, RowLook, Ui, item};

/// An item on the workbench with the parts that the player has put into it so far.
///
/// Nothing happens to it before he assembles it, so he can look at all of them first.
#[derive(Debug)]
pub(super) struct Assembly {
    pub item: ObjectId,
    /// What is in each slot, by its place in `BenchSlot::parts`.
    pub fitted: Vec<Option<usize>>,
    /// The slot that is explained.
    pub slot: usize,
    /// Whether he chooses from a list what goes into that slot.
    pub is_choosing: bool,
    /// For how long the item has been turning on its stage, in seconds.
    seconds: f32,
}

/// The slot of a lightsaber for the crystal that gives it its color. The first and the third are for power.
const COLOR: usize = 1;

/// Nothing, as a choice for a slot, and its picture.
pub(super) const NOTHING: u32 = 363;
const NOTHING_ICON: Both<&str> = Both("inone", "inone_blue");

impl Assembly {
    pub(super) fn of(item: ObjectId) -> Self {
        Self { item, fitted: Vec::new(), slot: 0, is_choosing: false, seconds: 0.0 }
    }

    /// Begins with what is in the item already.
    pub(super) fn begin(&mut self, item: &BenchItem) {
        self.fitted = item.slots.iter().map(|slot| slot.built_in).collect();
    }

    /// The item as it would be with these parts.
    pub(super) fn whole(&self, item: &BenchItem) -> ItemView {
        with_upgrades(item, &self.fitted)
    }

    /// The part that is in a slot now.
    pub(super) fn part<'a>(&self, item: &'a BenchItem, slot: usize) -> Option<&'a BenchPart> {
        let fitted = self.fitted.get(slot).copied().flatten();
        item.slots.get(slot)?.parts.get(fitted?)
    }

    /// Whether the slot that is explained is the one for the color of a lightsaber, which never is without one.
    pub(super) fn is_color(&self, item: &BenchItem) -> bool {
        is_color(item, self.slot)
    }

    /// How many the party has left of a part for a slot.
    pub(super) fn left(&self, item: &BenchItem, slot: usize, part: &BenchPart) -> usize {
        // The same crystal fits into both slots for power.
        let alike = || (0..item.slots.len()).filter(|other| is_color(item, *other) == is_color(item, slot));
        let is_same = |other: Option<&BenchPart>| other.is_some_and(|other| other.row == part.row);
        let built_in = |slot: usize| item.slots[slot].built_in.and_then(|place| item.slots[slot].parts.get(place));
        let before = alike().filter(|slot| is_same(built_in(*slot))).count();
        let now = alike().filter(|slot| is_same(self.part(item, *slot))).count();
        (part.item.count as usize + before).saturating_sub(now)
    }

    /// Shows what is in every slot and explains the one at which the player is. A slot has the number of its controls, a name,
    /// and a picture for as long as it is empty, which is dim when the party has nothing for it (K1 0x006c4d70, K2
    /// 0x008cbde0). Gives back the one that he presses.
    pub(super) fn show_slots(
        &mut self,
        ui: &mut Ui,
        item: &BenchItem,
        slots: &[(&str, u32, &str)],
        can_dim: bool,
    ) -> Option<usize> {
        let mut pressed = None;
        for (number, (slot, (tag, name, icon))) in item.slots.iter().zip(slots).enumerate() {
            let button = button(tag);
            if ui.entered() == Some(&button) {
                self.slot = number;
            }
            if ui.pressed(&button) {
                pressed = Some(number);
            }
            let picture = picture(tag);
            let mut name = ui.string(*name).to_string();
            if let Some(part) = self.part(item, number) {
                ui.picture(&picture, &part.item.icon);
                name = format!("{name}: {}", ui.words(&part.item.name));
            } else {
                ui.picture(&picture, icon);
                let is_missing = |part: &BenchPart| part.is_too_good || self.left(item, number, part) == 0;
                if can_dim && !is_color(item, number) && slot.parts.iter().all(is_missing) {
                    ui.alpha(&picture, 0.25);
                }
            }
            ui.name(&button, name);
        }
        self.slot = pressed.unwrap_or(self.slot);
        pressed
    }

    /// What the player can choose for the slot: nothing, where a slot can be empty, then what is in it, and then all others
    /// that the party has and that aren't in the item yet (K1 0x006c6500, K2 0x008ceb00). With them come their rows.
    pub(super) fn choices(&self, ui: &mut Ui, item: &BenchItem) -> (Vec<Option<usize>>, Vec<Row>) {
        let current = self.fitted[self.slot];
        let parts = &item.slots[self.slot].parts;
        let is_used = |part: &BenchPart| {
            let others = if self.is_color(item) { [COLOR; 2] } else { [0, 2] };
            others.iter().any(|slot| self.part(item, *slot).is_some_and(|other| other.row == part.row))
        };
        let mut choices = if self.is_color(item) { vec![] } else { vec![None] };
        choices.extend(current.map(Some));
        let free = parts.iter().enumerate();
        let free = free.filter(|(_, part)| self.left(item, self.slot, part) > 0 && !is_used(part));
        choices.extend(free.map(|(number, _)| Some(number)));
        let row = |choice: &Option<usize>| match choice.and_then(|part| parts.get(part)) {
            Some(part) => {
                let left = self.left(item, self.slot, part).max(1) as u32;
                let count = if *choice == current { 1 } else { left };
                let state = if part.is_too_good { ItemState::Unfit } else { ItemState::Usual };
                item::row(ui, &ItemView { count, ..part.item.clone() }, state)
            }
            None => {
                let icon = ui.of_game(NOTHING_ICON).into();
                let look = RowLook::Item { icon, count: 1, state: ItemState::Usual };
                Row::new(&*ui.string(NOTHING)).looking(look)
            }
        };
        let rows = choices.iter().map(row).collect();
        (choices, rows)
    }

    /// Builds everything together or leaves the item as it was, and goes back to where the player came from. When a script has
    /// put the item here, the game closes the whole bench (K1 0x006c5e90).
    pub(super) fn end(&self, ui: &mut Ui, bench: &WorkbenchView, item: &BenchItem, is_assembled: bool) {
        let is_new = item.slots.iter().map(|slot| slot.built_in).ne(self.fitted.iter().copied());
        if is_assembled && is_new {
            let parts = (0..self.fitted.len()).map(|slot| self.part(item, slot).map(|part| part.row)).collect();
            ui.command(Command::Item(ItemCommand::Upgrade { item: self.item, parts }));
        } else if bench.only.is_some() {
            ui.command(Command::Item(ItemCommand::Close));
        }
        if bench.only.is_none() {
            ui.close();
        }
    }

    /// The item on its stage, whose model has a hook with its own camera for every type of item (K1 0x006c3630, K2
    /// 0x008cd2c0).
    pub(super) fn stage(&mut self, ui: &mut Ui, item: &BenchItem, whole: &ItemView) -> Stage {
        self.seconds += ui.seconds;
        let base = whole.base;
        let number = |ui: &mut Ui, column: &str| {
            let table = ui.table("baseitems")?;
            table.int(base.into(), table.column(column))
        };
        // The heavy armor and the robes of K2 stand where its light armor does.
        let kind = match number(ui, "itemtype").unwrap_or(0) {
            36..=38 if ui.game() == Game::K2 => 31,
            kind => kind,
        };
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

/// The button of a slot, and the picture on it.
pub(super) fn button(number: &str) -> String {
    format!("BTN_UPGRADE{number}")
}

pub(super) fn picture(number: &str) -> String {
    format!("LBL_UPGRADE{number}")
}

fn is_color(item: &BenchItem, slot: usize) -> bool {
    item.kind == BenchKind::Lightsaber && slot == COLOR
}
