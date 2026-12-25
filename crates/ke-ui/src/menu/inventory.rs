use ke_formats::{Game, TwoDa};
use ke_frame::{Command, ItemCommand, ItemView, ObjectId, PersonView};

use super::people::{self, People};
use super::{Page, bar, lessons};
use crate::{Adjust, Direction, ItemState, Look, Row, Screen, Sound, Ui, color, item};

/// What the party has (K1 0x006b34c0, K2 0x008a6170).
#[derive(Debug, Default)]
pub struct Inventory {
    people: People,
    /// New things that the player has looked at. Their mark goes when the page closes (K1 0x006b4430), in K2 as soon as he
    /// looks at another one (K2 0x008a83d0).
    seen: Vec<ObjectId>,
}

const LIST: &str = "LB_ITEMS";

/// A kind of things that the list of K1 can show.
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

/// The kinds of things that K2 knows, each with the button that shows only those. A key to the sides goes from one to the
/// next (K2 0x008a8cf0, 0x008a8880).
const KINDS: [(&str, Kind); 7] = [
    ("BTN_ALL", |_, _| true),
    ("BTN_DATAPADS", |_, base| base.is_data_pad),
    ("BTN_WEAPONS", |_, base| base.is_weapon),
    ("BTN_ARMOR", |_, base| base.slots & 0x78b != 0 && !base.is_weapon),
    ("BTN_USEABLE", |item, _| is_medicine(item)),
    ("BTN_QUESTS", |item, _| item.is_plot),
    ("BTN_MISC", |item, base| base.slots == 0 && !base.is_data_pad && !is_medicine(item)),
];

type Kind = fn(&ItemView, &Base) -> bool;

/// What `baseitems.2da` says about a kind of things.
struct Base {
    /// The places for equipment where it fits, as bits.
    slots: i32,
    is_data_pad: bool,
    is_weapon: bool,
}

/// The rows of adrenaline, stimulants, medicine and parts for droids, which K2 calls useable.
fn is_medicine(item: &ItemView) -> bool {
    (53..=56).contains(&item.base)
}

impl Base {
    /// K2 0x008a8df0.
    fn of(table: &TwoDa, item: &ItemView) -> Self {
        let number = |column| table.int(item.base.into(), table.column(column)).unwrap_or(0);
        let slots = number("equipableslots");
        // What a droid wears at its arms is a weapon.
        let is_weapon = slots & 0x30 != 0 || slots & 0x180 != 0 && number("droidorhuman") == 2;
        Self { slots, is_data_pad: number("itemtype") == 24, is_weapon }
    }
}

/// Texts by their places in the table of all texts.
mod texts {
    pub const INVENTORY: u32 = 32171;
    pub const SHOW: u32 = 42359;
    pub const ONE_PER_ROUND: u32 = 42409;
}

/// What the leader wears, and then what the party carries, of the chosen kind.
fn shown<'v>(ui: &mut Ui<'v>, leader: Option<&'v PersonView>) -> Vec<(&'v ItemView, bool)> {
    let mut worn: Vec<_> = leader.iter().flat_map(|leader| &leader.places).collect();
    // The original goes through the places by their numbers (K1 0x006b4810, K2 0x008a7ba0).
    worn.sort_by_key(|place| place.slot);
    let worn = worn.into_iter().filter_map(|place| Some((place.worn.as_ref()?, true)));
    let mut all: Vec<_> = worn.chain(ui.game.menu.items.iter().map(|item| (item, false))).collect();
    let filter = ui.habits.filter;
    match ui.game() {
        Game::K1 => all.retain(|(item, _)| (FILTERS[filter].shows)(item)),
        Game::K2 => {
            if let Some(bases) = ui.table("baseitems") {
                all.retain(|(item, _)| (KINDS[filter].1)(item, &Base::of(&bases, item)));
            }
        }
    }
    all
}

impl Inventory {
    /// The part of the page that is K1's: who has it, his numbers, and one button for all kinds of things. Says whether the
    /// player has asked for another list.
    fn head(&mut self, ui: &mut Ui) -> bool {
        let game = ui.game;
        let menu = &game.menu;
        let mut is_fresh = false;
        if menu.is_home {
            // The original never fills them here.
            people::hide_portraits(ui);
        } else {
            is_fresh = self.people.choose(ui);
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
        if let Some(leader) = menu.people.first() {
            ui.picture("LBL_PORT", &leader.portrait);
            people::show_points(ui, "LBL_VIT", leader);
            ui.text("LBL_DEF", leader.defence.value.to_string());
        }
        is_fresh
    }

    /// The same for K2, which has a button for each kind.
    fn head_in_k2(&mut self, ui: &mut Ui) -> bool {
        let is_other_leader = self.people.choose(ui);
        let old = ui.habits.filter;
        let step = match ui.beyond(LIST) {
            Some(Direction::Left) => KINDS.len() - 1,
            Some(Direction::Right) => 1,
            _ => 0,
        };
        let pressed = KINDS.iter().position(|(button, _)| ui.pressed(button));
        let kind = pressed.unwrap_or((old + step) % KINDS.len());
        ui.habits.filter = kind;
        ui.color(KINDS[kind].0, color::LIT);
        is_other_leader || kind != old
    }

    fn forget_new(&mut self, ui: &mut Ui) {
        for item in self.seen.drain(..) {
            ui.command(Command::Item(ItemCommand::See(item)));
        }
    }

    /// The leader wants to use something (K1 0x006b25e0, K2 0x008a8480).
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
            fleeting: &["BTN_USEITEM", "BTN_EXIT"],
            takes_tab: true,
            ..bar::look("inventory")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        people::adjust(layout);
        match layout.game() {
            Game::K1 => layout.fleeting("BTN_QUESTITEMS"),
            Game::K2 => KINDS.iter().for_each(|(button, _)| layout.fleeting(button)),
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        if ui.is_first {
            ui.teach(lessons::INVENTORY);
        }
        let is_asked = match ui.game() {
            Game::K1 => self.head(ui),
            Game::K2 => self.head_in_k2(ui),
        };
        let is_fresh = ui.is_first || is_asked;
        let leader = self.people.person(ui);
        let items = shown(ui, leader);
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
        if ui.game() == Game::K2 && self.seen.first() != chosen.map(|item| &item.object) {
            self.forget_new(ui);
        }
        if let Some(item) = chosen.filter(|item| item.is_new && !self.seen.contains(&item.object)) {
            self.seen.push(item.object);
        }
        let can_use = chosen.is_some_and(|item| item.refusal.is_none()) && !menu.has_used_item;
        if !can_use {
            ui.dim("BTN_USEITEM");
        } else if ui.game() == Game::K1 {
            // It keeps this color while it is lit (0x006b4bb0).
            ui.color("BTN_USEITEM", color::PLAIN);
        }
        if let Some(item) = pressed.and_then(|row| items.get(row)).map(|(item, _)| *item) {
            Self::use_item(ui, item);
        } else if let (true, Some(item)) = (ui.pressed("BTN_USEITEM"), chosen) {
            Self::use_item(ui, item);
        }

        ui.text("LBL_CREDITS_VALUE", menu.credits.to_string());
        if bar::run(ui, Page::Inventory) || bar::leave(ui, "BTN_EXIT") {
            self.forget_new(ui);
        }
    }
}
