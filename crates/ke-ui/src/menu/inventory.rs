use ke_frame::{Command, ItemCommand, ItemView, MenuView, ObjectId};

use super::people::{self, People};
use super::{Page, bar, lessons};
use crate::{Adjust, ItemState, Look, Row, Screen, Ui, color, item};

/// What the party has (K1 0x006b34c0).
#[derive(Debug, Default)]
pub struct Inventory {
    people: People,
    /// New things that the player has looked at. Their mark goes when the page closes (K1 0x006b4430).
    seen: Vec<ObjectId>,
}

const LIST: &str = "LB_ITEMS";

/// A kind of things that the list can show.
struct Filter {
    /// Its name, by its place in the table of all texts.
    name: u32,
    shows: fn(&ItemView) -> bool,
}

/// One kind after the other (K1 0x00756444, 0x006b2c90).
const FILTERS: [Filter; 6] = [
    Filter { name: 41822, shows: |_| true },
    Filter { name: 42165, shows: |item| item.is_new },
    Filter { name: 41818, shows: |item| item.is_plot },
    Filter { name: 41821, shows: |item| item.is_wearable },
    Filter { name: 41819, shows: |item| !item.is_plot && !item.is_wearable },
    Filter { name: 41820, shows: |item| item.is_usable },
];

/// Texts by their places in the table of all texts.
mod texts {
    pub const INVENTORY: u32 = 32171;
    pub const SHOW: u32 = 42359;
    pub const ONE_PER_ROUND: u32 = 42409;
}

/// What the leader wears, and then what the party carries.
fn shown(menu: &MenuView, filter: usize) -> impl Iterator<Item = (&ItemView, bool)> {
    let leader = menu.people.first();
    let mut worn: Vec<_> = leader.iter().flat_map(|leader| &leader.places).collect();
    // The original goes through the places by their numbers (K1 0x006b4810).
    worn.sort_by_key(|place| place.slot);
    let worn = worn.into_iter().filter_map(|place| Some((place.worn.as_ref()?, true)));
    worn.chain(menu.items.iter().map(|item| (item, false))).filter(move |(item, _)| (FILTERS[filter].shows)(item))
}

impl Inventory {
    /// The leader wants to use something (K1 0x006b25e0).
    fn use_item(ui: &mut Ui, item: &ItemView) {
        let refusal = if item.refusal.is_none() && ui.game.menu.has_used_item {
            Some(texts::ONE_PER_ROUND)
        } else {
            item.refusal
        };
        match refusal {
            Some(refusal) => {
                let refusal = ui.string(refusal);
                ui.tell(refusal);
            }
            None => ui.command(Command::Item(ItemCommand::Use(item.object))),
        }
    }
}

impl Screen for Inventory {
    fn look(&self) -> Look {
        Look {
            first: LIST,
            // Nothing binds the arrows here.
            unused: &["BTN_CHARLEFT", "BTN_CHARRIGHT"],
            fleeting: &["BTN_USEITEM", "BTN_QUESTITEMS", "BTN_EXIT"],
            takes_tab: true,
            ..bar::look("inventory")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        people::adjust(layout);
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        if ui.is_first {
            ui.teach(lessons::INVENTORY);
        }
        let mut is_fresh = ui.is_first;
        if menu.is_home {
            // The original never fills them here.
            people::hide_portraits(ui);
        } else {
            is_fresh |= self.people.choose(ui);
        }
        if ui.pressed("BTN_QUESTITEMS") {
            ui.habits.filter = (ui.habits.filter + 1) % FILTERS.len();
            is_fresh = true;
        }
        let filter = ui.habits.filter;
        let next = FILTERS[(filter + 1) % FILTERS.len()].name;
        let [title, name, show, next] =
            [texts::INVENTORY, FILTERS[filter].name, texts::SHOW, next].map(|text| ui.string(text));
        ui.text("LBL_INV", format!("{title} - {name}"));
        ui.text("BTN_QUESTITEMS", format!("{show} {next}"));

        let items: Vec<_> = shown(menu, filter).collect();
        let rows: Vec<Row> = items
            .iter()
            .map(|(item, is_worn)| {
                let state = if item.is_new { ItemState::New } else { ItemState::Usual };
                if *is_worn { item::worn_row(ui, item, state) } else { item::row(ui, item, state) }
            })
            .collect();
        // The list stays where it is when something in it was used up (K1 0x006b4810).
        let (place, row) = (ui.scrolled(LIST), ui.chosen(LIST));
        let pressed = ui.list(LIST, &rows);
        if is_fresh {
            ui.choose(LIST, 0);
        } else {
            if let Some(row) = row {
                ui.choose(LIST, row.min(rows.len().saturating_sub(1)));
            }
            ui.scroll_to(LIST, place);
        }
        let chosen = ui.chosen(LIST).and_then(|row| items.get(row)).map(|(item, _)| *item);

        let text = chosen.map(|item| item::text(ui, item)).unwrap_or_default();
        ui.description("LB_DESCRIPTION", text);
        if let Some(item) = chosen.filter(|item| item.is_new && !self.seen.contains(&item.object)) {
            self.seen.push(item.object);
        }
        let can_use = chosen.is_some_and(|item| item.refusal.is_none()) && !menu.has_used_item;
        ui.color("BTN_USEITEM", if can_use { color::PLAIN } else { color::DISABLED });
        if let Some(item) = pressed.and_then(|row| items.get(row)).map(|(item, _)| *item) {
            Self::use_item(ui, item);
        } else if let (true, Some(item)) = (ui.pressed("BTN_USEITEM"), chosen) {
            Self::use_item(ui, item);
        }

        ui.text("LBL_CREDITS_VALUE", menu.credits.to_string());
        if let Some(leader) = menu.people.first() {
            ui.picture("LBL_PORT", &leader.portrait);
            people::show_points(ui, "LBL_VIT", leader);
            ui.text("LBL_DEF", leader.defence.value.to_string());
        }

        if bar::run(ui, Page::Inventory) || bar::leave(ui, "BTN_EXIT") {
            for item in self.seen.drain(..) {
                ui.command(Command::Item(ItemCommand::See(item)));
            }
        }
    }
}
