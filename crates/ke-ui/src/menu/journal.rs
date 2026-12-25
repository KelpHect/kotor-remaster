use ke_formats::Game;
use ke_frame::{Command, PartyCommand, QuestOrder, QuestView};

use super::{Messages, Page, QuestItems, bar};
use crate::{Adjust, Direction, Look, Row, RowLook, Screen, Ui, color};

/// The quests (K1 0x00644a40, K2 0x007fae60).
#[derive(Debug, Default)]
pub struct Journal {
    /// The tags of those whose new entries the player has read. They stop being new when he leaves the list, in K2 already when
    /// he goes on to another one (K2 0x007fc770).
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

/// The orders of K2, each with its button. Its program doesn't know the one for the priority (K2 0x007fcdd0).
const BUTTONS: [(&str, QuestOrder); 3] = [
    ("BTN_FILTER_TIME", QuestOrder::Received),
    ("BTN_FILTER_NAME", QuestOrder::Name),
    ("BTN_FILTER_PLANET", QuestOrder::Planet),
];

/// Texts by their places in the table of all texts.
mod texts {
    pub const ENDED: u32 = 32177;
    pub const ACTIVE: u32 = 32178;
    pub const SORT: u32 = 42566;
    /// The titles in K2, behind which the buttons with the orders stand.
    pub const ACTIVE_BY: u32 = 49145;
    pub const ENDED_BY: u32 = 49146;
}

/// Goes to the other list. Says which one is shown.
fn swap_lists(ui: &mut Ui, is_pressed: bool) -> bool {
    ui.habits.ended_quests ^= is_pressed;
    ui.habits.ended_quests
}

impl Journal {
    fn forget_new(&mut self, ui: &mut Ui) {
        for tag in self.read.drain(..) {
            ui.command(Command::Party(PartyCommand::ReadQuest(tag)));
        }
    }

    /// The title of K1 and its two buttons, for the other list and for another order. Says whether the list is another one now.
    fn head(&mut self, ui: &mut Ui) -> bool {
        let menu = &ui.game.menu;
        let is_other_list = ui.pressed("BTN_SWAPTEXT");
        if is_other_list {
            self.forget_new(ui);
        }
        let ended = swap_lists(ui, is_other_list);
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
        is_other_list || is_sorted
    }

    /// The same for K2. Its button for the other list says which one is shown, and both lists have the same order (K2 0x007fbd90,
    /// 0x007fcf00).
    fn head_in_k2(&mut self, ui: &mut Ui) -> bool {
        let menu = &ui.game.menu;
        let shown = if ui.habits.ended_quests { &menu.ended_quests } else { &menu.quests };
        let old = BUTTONS.iter().position(|(_, order)| *order == shown.order).unwrap_or(0);
        let is_other_list = ui.pressed("BTN_SWAPTEXT");
        if is_other_list {
            self.forget_new(ui);
        }
        let ended = swap_lists(ui, is_other_list);
        let step = match ui.beyond(LIST) {
            Some(Direction::Left) => BUTTONS.len() - 1,
            Some(Direction::Right) => 1,
            _ => 0,
        };
        let pressed = BUTTONS.iter().position(|(button, _)| ui.pressed(button));
        let order = pressed.unwrap_or((old + step) % BUTTONS.len());
        if order != old || is_other_list {
            ui.command(Command::Party(PartyCommand::SortQuests { ended, order: BUTTONS[order].1 }));
        }
        ui.color(BUTTONS[order].0, color::LIT);
        let title = ui.string(if ended { texts::ENDED_BY } else { texts::ACTIVE_BY });
        ui.text("BTN_SWAPTEXT", title);
        is_other_list || order != old
    }

    /// What stands beside the list: the planet and the newest entry (K1 0x00645100, K2 0x007fc390).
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
            fleeting: &["BTN_QUESTITEMS", "BTN_SWAPTEXT", "BTN_SORT", "BTN_EXIT", "BTN_MESSAGES"],
            unused: &["BTN_FILTER_PRIORITY"],
            ..bar::look("journal")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        layout.choose_by_click(LIST);
        BUTTONS.iter().for_each(|(button, _)| layout.fleeting(button));
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        let is_fresh = match ui.game() {
            Game::K1 => self.head(ui),
            Game::K2 => self.head_in_k2(ui),
        };
        let list = if ui.habits.ended_quests { &menu.ended_quests } else { &menu.quests };
        let row = |quest: &QuestView| {
            let look = if quest.is_new { RowLook::New } else { RowLook::Framed };
            Row::new(&*ui.words(&quest.name)).looking(look)
        };
        let rows: Vec<Row> = list.quests.iter().map(row).collect();
        ui.list(LIST, &rows);
        if is_fresh {
            ui.choose(LIST, 0);
        }
        let quest = ui.chosen(LIST).and_then(|row| list.quests.get(row));
        let text = quest.map(|quest| Self::text(ui, quest)).unwrap_or_default();
        ui.description("LBL_ITEM_DESCRIPTION", text);
        if ui.game() == Game::K2 && self.read.first() != quest.map(|quest| &quest.tag) {
            self.forget_new(ui);
        }
        if let Some(quest) = quest.filter(|quest| quest.is_new && !self.read.contains(&quest.tag)) {
            self.read.push(quest.tag.clone());
        }

        if ui.has("BTN_QUESTITEMS") && ui.pressed("BTN_QUESTITEMS") {
            ui.open(QuestItems);
        }
        if bar::run(ui, Page::Journal) || bar::leave(ui, "BTN_EXIT") {
            self.forget_new(ui);
        } else if ui.has("BTN_MESSAGES") && ui.pressed("BTN_MESSAGES") {
            self.forget_new(ui);
            ui.open(Messages);
            ui.close();
        }
    }
}
