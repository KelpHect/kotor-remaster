use ke_frame::ItemView;

use crate::{ItemState, Look, Row, Screen, Ui, item};

/// What the party has for its quests, opened from the journal (K1 0x006d26c0).
#[derive(Debug)]
pub struct QuestItems;

const LIST: &str = "LB_ITEMS";

impl Screen for QuestItems {
    fn look(&self) -> Look {
        Look { layout: "questitem", first: LIST, fleeting: &["BTN_BACK"], backdrop: Some("back"), ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let items: Vec<&ItemView> = game.menu.items.iter().filter(|item| item.is_plot).collect();
        let rows: Vec<Row> = items.iter().map(|item| item::row(ui, item, ItemState::Usual)).collect();
        ui.list(LIST, &rows);
        let chosen = ui.chosen(LIST).and_then(|row| items.get(row).copied());
        let text = chosen.map(|item| item::text(ui, item)).unwrap_or_default();
        ui.description("LB_ITEM_DESCRIPTION", text);
        if ui.goes_back("BTN_BACK") {
            ui.close();
        }
    }
}
