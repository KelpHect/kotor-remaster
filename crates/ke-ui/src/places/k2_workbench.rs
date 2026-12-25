use ke_frame::{BenchItem, BenchKind, BenchPart, Command, ItemCommand, ObjectId};

use super::assembly::{Assembly, NOTHING, button, picture};
use super::craft::{Craft, Station};
use super::leaves;
use super::workbench::{bench, with_upgrades};
use crate::{Adjust, ItemState, Look, PadButton, Row, Screen, Sound, Ui, color, item};

/// The first page of the workbench in K2: everything that can be changed, or one kind of it (K2 0x008c6650).
#[derive(Debug, Default)]
pub(super) struct Upgradable {
    /// Which kind the list shows, by its place in [`KINDS`].
    kind: usize,
}

/// The buttons for the kinds, the first one for everything.
const KINDS: [(&str, Option<BenchKind>); 5] = [
    ("BTN_ALL", None),
    ("BTN_LIGHTSABER", Some(BenchKind::Lightsaber)),
    ("BTN_RANGED", Some(BenchKind::Ranged)),
    ("BTN_MELEE", Some(BenchKind::Melee)),
    ("BTN_ARMOR", Some(BenchKind::Armor)),
];

const ITEMS: &str = "LB_UPGRADELIST";
const UPGRADE: &str = "BTN_UPGRADEITEMS";
const CREATE: &str = "BTN_CREATEITEMS";

/// What the button does that leads to the things that can be made. The original shows nothing of it.
const VIEW_NEW_ITEMS: u32 = 117_945;

impl Screen for Upgradable {
    fn look(&self) -> Look {
        Look {
            layout: "upgradesel",
            first: ITEMS,
            fleeting: &[UPGRADE, "BTN_BACK"],
            backdrop: Some("back"),
            boxes: Some(color::BLUE_FRAME),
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
        // A script can leave the player no choice (K2 0x008c70b0).
        if ui.is_first {
            if let Some(item) = bench.only {
                ui.open(Slots::of(item));
            } else if bench.only_crafts {
                ui.open(Craft::at(Station::Workbench));
            }
        }
        if bench.only.is_some() || bench.only_crafts {
            return;
        }
        for (kind, (button, _)) in KINDS.into_iter().enumerate() {
            if ui.pressed(button) {
                self.kind = kind;
            }
        }
        self.kind = turn_page(ui, self.kind, KINDS.len());
        let (button, kind) = KINDS[self.kind];
        ui.mark(button);

        let items: Vec<&BenchItem> =
            bench.items.iter().filter(|item| kind.is_none_or(|kind| kind == item.kind)).collect();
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
        if items.is_empty() {
            ui.disable(UPGRADE);
        } else if ui.pressed(UPGRADE) {
            pressed = chosen;
        }
        if let Some(item) = pressed.and_then(|row| items.get(row)) {
            ui.open(Slots::of(item.item.object));
        }
        if bench.craft.is_none() {
            ui.hide(CREATE);
        } else {
            let name = ui.string(VIEW_NEW_ITEMS);
            ui.name(CREATE, name);
            if ui.pressed(CREATE) {
                ui.open(Craft::at(Station::Workbench));
            }
        }
        if leaves(ui, Some("BTN_BACK")) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }
}

/// Which of so many pages the player is at after he has turned them with a controller. After the last one comes the first
/// (K2 0x008c7330, 0x008d4260).
pub(super) fn turn_page(ui: &Ui, page: usize, count: usize) -> usize {
    if ui.pad_pressed(PadButton::LeftShoulder) {
        (page + count - 1) % count
    } else if ui.pad_pressed(PadButton::RightShoulder) {
        (page + 1) % count
    } else {
        page
    }
}

/// The slots of an item on the workbench of K2, and what goes into them (K2 0x008c9e10).
#[derive(Debug)]
struct Slots(Assembly);

/// The controls of slots are named by these numbers.
const NUMBERS: [&str; 9] = ["31", "32", "33", "31_LS", "32_LS", "33_LS", "34_LS", "35_LS", "36_LS"];

const PARTS: &str = "LB_ITEMS";
const DESCRIPTION: &str = "LB_DESC";
const NAME: &str = "LBL_SLOTNAME";
const PROPERTIES: &str = "LBL_PROPERTY";
const ASSEMBLE: &str = "BTN_ASSEMBLE";
const ACCEPT: &str = "BTN_OK";

/// The part is too good for the item.
const DOES_NOT_FIT: u32 = 116_713;

/// The slots of a kind of items: the numbers of their controls, what they are called, and their pictures while they are
/// empty (K2 0x009a84e8).
fn slots(kind: BenchKind) -> &'static [(&'static str, u32, &'static str)] {
    match kind {
        BenchKind::Lightsaber => &[
            ("31_LS", 48473, "i_powerc"),
            ("32_LS", 48472, "i_powerc"),
            ("33_LS", 48473, "i_powerc"),
            ("34_LS", 48464, "i_lens"),
            ("35_LS", 48465, "i_emitter"),
            ("36_LS", 48466, "i_lsenergy"),
        ],
        BenchKind::Ranged => &[("31", 48471, "i_scope"), ("32", 48470, "i_energy"), ("33", 48469, "i_imp_eng")],
        BenchKind::Melee => &[("31", 48467, "i_grip"), ("32", 48468, "i_edge"), ("33", 48466, "i_vcell")],
        BenchKind::Armor => &[("31", 48475, "i_armorrein"), ("32", 48474, "i_armorrein")],
    }
}

impl Slots {
    fn of(item: ObjectId) -> Self {
        Self(Assembly::of(item))
    }

    /// Shows the slots and the item (K2 0x008cd8e0, 0x008ce3f0).
    fn show_slots(&mut self, ui: &mut Ui, item: &BenchItem) {
        self.0.is_choosing = self.0.show_slots(ui, item, slots(item.kind), true).is_some();
        let (name, properties) = match self.0.part(item, self.0.slot) {
            Some(part) => (ui.words(&part.item.name), item::properties(ui, &part.properties)),
            None => {
                let name = slots(item.kind).get(self.0.slot).map_or(NOTHING, |(_, name, _)| *name);
                (ui.string(name), String::new())
            }
        };
        ui.text(NAME, name);
        ui.text(PROPERTIES, properties);
        let whole = self.0.whole(item);
        let text = item::text(ui, &whole);
        ui.description(DESCRIPTION, text);
        let stage = self.0.stage(ui, item, &whole);
        ui.stage(if item.kind == BenchKind::Lightsaber { "3D_MODEL_LS" } else { "3D_MODEL" }, stage);
    }

    /// Lets the player choose a part (K2 0x008ceb00, 0x008ccb80, 0x008cdb00).
    fn show_parts(&mut self, ui: &mut Ui, item: &BenchItem) {
        let (choices, rows) = self.0.choices(ui, item);
        let part =
            |row: Option<usize>| -> Option<&BenchPart> { item.slots[self.0.slot].parts.get((*choices.get(row?)?)?) };
        let mut pressed = ui.list(PARTS, &rows);
        let chosen = ui.chosen(PARTS);
        let text = part(chosen).map_or_else(String::new, |part| item::text(ui, &part.item));
        ui.description(DESCRIPTION, text);
        if ui.pressed(ACCEPT) {
            pressed = chosen;
        }
        if part(pressed).is_some_and(|part| part.is_too_good) {
            let text = ui.string(DOES_NOT_FIT);
            ui.tell(text);
        } else if let Some(choice) = pressed.and_then(|row| choices.get(row)) {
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

impl Screen for Slots {
    fn look(&self) -> Look {
        Look {
            layout: "upgrade",
            fleeting: &[ASSEMBLE, ACCEPT, "BTN_BACK"],
            backdrop: Some("back"),
            boxes: Some(color::BLUE_FRAME),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.press_sound(ASSEMBLE, Sound::UPGRADE);
        layout.choose_by_click(PARTS);
        for number in NUMBERS {
            layout.pulse_filling(&button(number));
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(bench) = bench(ui) else { return ui.close() };
        let Some(item) = bench.items.iter().find(|item| item.item.object == self.0.item) else { return ui.close() };
        if ui.is_first {
            self.0.begin(item);
            ui.activate(&button(slots(item.kind)[0].0));
        }
        let name = ui.words(&item.item.name);
        ui.text("LBL_TITLE", name);

        // K2 0x008cb2f0.
        let is_choosing = self.0.is_choosing;
        for number in NUMBERS {
            if is_choosing || slots(item.kind).iter().all(|(tag, ..)| *tag != number) {
                ui.hide(&button(number));
                ui.hide(&picture(number));
            }
        }
        let hidden: &[&str] = match item.kind {
            _ if is_choosing => &["3D_MODEL", "3D_MODEL_LS", NAME, PROPERTIES, ASSEMBLE],
            BenchKind::Lightsaber => &["3D_MODEL", PARTS, ACCEPT],
            _ => &["3D_MODEL_LS", PARTS, ACCEPT],
        };
        hidden.iter().for_each(|tag| ui.hide(tag));
        if is_choosing {
            self.show_parts(ui, item);
            if self.0.is_choosing && leaves(ui, Some("BTN_BACK")) {
                self.end_choice(ui, item);
            }
            return;
        }
        self.show_slots(ui, item);
        if self.0.is_choosing {
            ui.activate(PARTS);
            ui.choose(PARTS, 0);
        }
        let is_assembled = ui.pressed(ASSEMBLE) || ui.pad_pressed(PadButton::X);
        if is_assembled || leaves(ui, Some("BTN_BACK")) {
            self.0.end(ui, bench, item, is_assembled);
        }
    }
}
