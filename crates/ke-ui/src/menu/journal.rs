use ke_frame::{Command, PartyCommand, QuestOrder, QuestView};

use super::{Page, QuestItems, bar};
use crate::{Adjust, Look, Row, RowLook, Screen, Ui};

/// The quests (K1 0x00644a40).
#[derive(Debug, Default)]
pub struct Journal {
    /// The tags of those whose new entries the player has read. They stop being new when he leaves the list.
    read: Vec<String>,
}

const LIST: &str = "LB_ITEMS";

/// The orders, one after the other, with their names (K1 0x007a2474).
const ORDERS: [(QuestOrder, u32); 4] = [
    (QuestOrder::Received, 32173),
    (QuestOrder::Name, 32174),
    (QuestOrder::Priority, 32175),
    (QuestOrder::Planet, 32176),
];

/// Texts by their places in the table of all texts.
mod texts {
    pub const ENDED: u32 = 32177;
    pub const ACTIVE: u32 = 32178;
    pub const SORT: u32 = 42566;
}

impl Journal {
    fn forget_new(&mut self, ui: &mut Ui) {
        for tag in self.read.drain(..) {
            ui.command(Command::Party(PartyCommand::ReadQuest(tag)));
        }
    }

    /// What stands beside the list: the planet and the newest entry (K1 0x00645100).
    fn text(ui: &mut Ui, quest: &QuestView) -> String {
        let text = ui.words(&quest.text);
        let table = ui.table("planetary");
        let planet = quest.planet.and_then(|planet| {
            let table = table.as_ref()?;
            table.int(planet.into(), table.column("name"))
        });
        match planet {
            Some(planet) => format!("{}:\n{text}", ui.string(planet as u32)),
            None => text.to_string(),
        }
    }
}

impl Screen for Journal {
    fn look(&self) -> Look {
        Look {
            first: LIST,
            fleeting: &["BTN_QUESTITEMS", "BTN_SWAPTEXT", "BTN_SORT", "BTN_EXIT"],
            ..bar::look("journal")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        layout.choose_by_click(LIST);
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        let is_other_list = ui.pressed("BTN_SWAPTEXT");
        if is_other_list {
            self.forget_new(ui);
            ui.habits.ended_quests = !ui.habits.ended_quests;
        }
        let ended = ui.habits.ended_quests;
        let list = if ended { &menu.ended_quests } else { &menu.quests };
        let order = ORDERS.iter().position(|(order, _)| *order == list.order).unwrap_or(0);
        let next = (order + 1) % ORDERS.len();
        let is_sorted = ui.pressed("BTN_SORT");
        if is_sorted {
            ui.command(Command::Party(PartyCommand::SortQuests { ended, order: ORDERS[next].0 }));
        }
        let (title, other) = if ended { (texts::ENDED, texts::ACTIVE) } else { (texts::ACTIVE, texts::ENDED) };
        let [title, other, sort] = [title, other, texts::SORT].map(|text| ui.string(text));
        let [order, next] = [order, next].map(|order| ui.string(ORDERS[order].1));
        ui.text("LBL_TITLE", format!("{title} - {order}"));
        ui.text("BTN_SWAPTEXT", other);
        ui.text("BTN_SORT", format!("{sort} {next}"));

        let row = |quest: &QuestView| {
            let look = if quest.is_new { RowLook::New } else { RowLook::Framed };
            Row::new(&*ui.words(&quest.name)).looking(look)
        };
        let rows: Vec<Row> = list.quests.iter().map(row).collect();
        ui.list(LIST, &rows);
        if is_other_list || is_sorted {
            ui.choose(LIST, 0);
        }
        let quest = ui.chosen(LIST).and_then(|row| list.quests.get(row));
        let text = quest.map(|quest| Self::text(ui, quest)).unwrap_or_default();
        ui.description("LBL_ITEM_DESCRIPTION", text);
        if let Some(quest) = quest.filter(|quest| quest.is_new && !self.read.contains(&quest.tag)) {
            self.read.push(quest.tag.clone());
        }

        if ui.pressed("BTN_QUESTITEMS") {
            ui.open(QuestItems);
        }
        if bar::run(ui, Page::Journal) || bar::leave(ui, "BTN_EXIT") {
            self.forget_new(ui);
        }
    }
}
