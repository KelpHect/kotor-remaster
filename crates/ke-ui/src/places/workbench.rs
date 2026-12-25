use ke_frame::{BenchItem, BenchKind, Command, ItemCommand, ItemView, VisitView, WorkbenchView};

use super::k2_workbench::Upgradable;
use super::leaves;
use super::upgrade::Upgrade;
use crate::{Adjust, ItemState, Look, Row, Screen, Ui, item};

/// The workbench, on whose first page the player chooses what kind of item to work on (K1 0x006c78d0).
#[derive(Debug, Default)]
pub struct Workbench {
    /// The kind whose button was lit last.
    lit: Option<BenchKind>,
}

/// The kinds, their buttons and the pictures on these.
const KINDS: [(BenchKind, &str, &str); 4] = [
    (BenchKind::Lightsaber, "BTN_LIGHTSABER", "LBL_LSABER"),
    (BenchKind::Ranged, "BTN_RANGED", "LBL_RANGED"),
    (BenchKind::Melee, "BTN_MELEE", "LBL_MELEE"),
    (BenchKind::Armor, "BTN_ARMOR", "LBL_ARMOR"),
];

impl Screen for Workbench {
    fn look(&self) -> Look {
        Look {
            layout: "upgradesel",
            fleeting: &["BTN_UPGRADEITEMS", "BTN_BACK"],
            backdrop: Some("back"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        for (_, button, _) in KINDS {
            layout.usual_frame(button);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(bench) = bench(ui) else { return ui.close() };
        if let Some(item) = bench.only {
            // The player has no choice (K1 0x006c4520).
            if ui.is_first {
                ui.open(Upgrade::of(item));
            }
            return;
        }
        let has = |kind| bench.items.iter().any(|item| item.kind == kind);
        let mut chosen = None;
        for (kind, button, picture) in KINDS {
            if !has(kind) {
                ui.disable(button);
                ui.hide(picture);
                continue;
            }
            if self.lit.is_none() {
                ui.activate(button);
            }
            if self.lit.is_none() || ui.entered() == Some(button) {
                self.lit = Some(kind);
            }
            if ui.pressed(button) {
                chosen = Some(kind);
            }
        }
        // K1 0x006c2bd0.
        match self.lit.filter(|kind| has(*kind)) {
            Some(kind) if ui.pressed("BTN_UPGRADEITEMS") => chosen = Some(kind),
            Some(_) => {}
            None => ui.disable("BTN_UPGRADEITEMS"),
        }
        if let Some(kind) = chosen {
            ui.open(Items { kind });
        }
        if leaves(ui, Some("BTN_BACK")) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }

    fn in_k2(self) -> Box<dyn Screen> {
        Box::new(Upgradable::default())
    }
}

/// The items of one kind (K1 0x006c7630).
struct Items {
    kind: BenchKind,
}

const ITEMS: &str = "LB_ITEMS";

impl Screen for Items {
    fn look(&self) -> Look {
        Look {
            layout: "upgradeitems",
            first: ITEMS,
            fleeting: &["BTN_UPGRADEITEM", "BTN_BACK"],
            backdrop: Some("back"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(ITEMS);
        layout.stay(ITEMS);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(bench) = bench(ui) else { return ui.close() };
        let items: Vec<&BenchItem> = bench.items.iter().filter(|item| item.kind == self.kind).collect();
        // K1 0x006c5b90.
        let row = |item: &&BenchItem| match item.wearer {
            Some(_) => item::worn_row(ui, &item.item, ItemState::Usual),
            None => item::row(ui, &item.item, ItemState::Usual),
        };
        let rows: Vec<Row> = items.iter().map(row).collect();
        let mut pressed = ui.list(ITEMS, &rows);
        let chosen = ui.chosen(ITEMS);
        let text = match chosen.and_then(|row| items.get(row)) {
            Some(item) => {
                let built_in: Vec<Option<usize>> = item.slots.iter().map(|slot| slot.built_in).collect();
                item::text(ui, &with_upgrades(item, &built_in))
            }
            None => String::new(),
        };
        ui.description("LB_DESCRIPTION", text);
        if ui.pressed("BTN_UPGRADEITEM") {
            pressed = chosen;
        }
        if let Some(item) = pressed.and_then(|row| items.get(row)) {
            ui.open(Upgrade::of(item.item.object));
        }
        if leaves(ui, Some("BTN_BACK")) {
            ui.close();
        }
    }
}

/// The bench that the player stands at.
pub(super) fn bench<'a>(ui: &Ui<'a>) -> Option<&'a WorkbenchView> {
    if let Some(VisitView::Workbench(bench)) = ui.game.visit.as_deref() { Some(bench) } else { None }
}

/// An item with these upgrades in its slots, which are named by their places in `BenchSlot::parts`.
pub(super) fn with_upgrades(item: &BenchItem, fitted: &[Option<usize>]) -> ItemView {
    let parts = || item.slots.iter().zip(fitted).filter_map(|(slot, part)| slot.parts.get((*part)?));
    let mut whole = parts().find_map(|part| part.result.as_ref()).map_or(&item.item, |result| &result.item).clone();
    whole.object = item.item.object;
    whole.properties.extend(parts().flat_map(|part| &part.properties));
    whole
}
