use std::mem;

use ke_formats::Game;
use ke_frame::{Command, Fit, HandView, ItemCommand, ItemView, MenuView, ObjectId, PersonView, PlaceView};

use super::people::{self, People};
use super::{Page, bar, foot, lessons};
use crate::{Adjust, Both, Frame, ItemState, Look, Row, RowLook, Screen, Sound, Ui, color, item, keys};

/// What somebody wears and holds, and what else would fit (K1 0x006ba980, K2 0x008a92d0).
#[derive(Debug, Default)]
pub struct Equipment {
    people: People,
    /// The place whose item is being chosen.
    choice: Option<Choice>,
    /// Whether something has been chosen since the page opened.
    has_chosen: bool,
    /// How long the button to swap the weapons rests.
    rest: f32,
}

/// A choice under way. Whatever row is lit is worn at once, so that the page shows what it does, and going back restores
/// what was there before.
#[derive(Debug)]
struct Choice {
    slot: u8,
    person: ObjectId,
    /// What was in the place before, and in the left hand.
    before: Option<ItemView>,
    left: Option<ItemView>,
    /// The rows stay as they were when the list was opened.
    rows: Vec<ListRow>,
    /// The row that is lit.
    lit: usize,
    /// The row whose item was put on last.
    tried: usize,
    /// Whether the left hand had to let go of what it held.
    has_left_off: bool,
}

/// A row of the list.
#[derive(Clone, Debug)]
struct ListRow {
    /// Nothing, for the first one, which takes off what is worn.
    item: Option<ItemView>,
    fit: Fit,
    is_worn: bool,
}

/// A place for equipment, as the page has it (K1 0x00756560).
struct Place {
    slot: u8,
    /// The end of the tags of its button and of the label on it.
    tag: &'static str,
    /// The end of the name of the picture that an empty one shows.
    icon: &'static str,
    /// What it is called for people and for droids.
    names: [u32; 2],
}

const HEAD: u8 = 0;
const BODY: u8 = 1;
const RIGHT_WEAPON: u8 = 4;
const LEFT_WEAPON: u8 = 5;
/// The other set of weapons, which only K2 has.
const RIGHT_WEAPON_2: u8 = 18;
const LEFT_WEAPON_2: u8 = 19;

const PLACES: [Place; 11] = [
    Place { slot: LEFT_WEAPON, tag: "WEAP_L", icon: "weap_l", names: [31378, 31378] },
    Place { slot: RIGHT_WEAPON, tag: "WEAP_R", icon: "weap_r", names: [31379, 31379] },
    Place { slot: HEAD, tag: "HEAD", icon: "head", names: [31375, 41810] },
    Place { slot: 7, tag: "ARM_L", icon: "forearm_l", names: [31376, 41814] },
    Place { slot: 8, tag: "ARM_R", icon: "forearm_r", names: [31377, 41814] },
    Place { slot: BODY, tag: "BODY", icon: "armor", names: [31380, 41813] },
    Place { slot: 3, tag: "HANDS", icon: "hands", names: [31383, 41811] },
    Place { slot: 9, tag: "IMPLANT", icon: "implant", names: [31388, 41811] },
    Place { slot: 10, tag: "BELT", icon: "belt", names: [31382, 41812] },
    Place { slot: LEFT_WEAPON_2, tag: "WEAP_L2", icon: "weap_l", names: [31378, 31378] },
    Place { slot: RIGHT_WEAPON_2, tag: "WEAP_R2", icon: "weap_r", names: [31379, 31379] },
];

/// The places that the layout of the game has.
fn places(ui: &Ui) -> &'static [Place] {
    if ui.has(SWAP) { &PLACES } else { &PLACES[..9] }
}

/// The hands that belong to a hand: the right and the left one of its set of weapons.
fn hands(slot: u8) -> [u8; 2] {
    if slot >= RIGHT_WEAPON_2 { [RIGHT_WEAPON_2, LEFT_WEAPON_2] } else { [RIGHT_WEAPON, LEFT_WEAPON] }
}

/// The button of K2 that swaps the sets of weapons, and how long it rests after that (K2 0x008aed10).
const SWAP: &str = "BTN_SWAPWEAPONS";
const REST: f32 = 1.0;

/// The buttons of K2 that lead to the others who are at home.
const NEIGHBOURS: [(&str, isize); 2] = [("BTN_PREVNPC", -1), ("BTN_NEXTNPC", 1)];

/// What is there only while the player looks at the places, besides these (K1 0x006b7680, K2 0x008acdd0).
const AROUND: Both<&[&str]> = Both(
    &["LBL_TXTBAR", "LBL_PORT_BORD", "LBL_PORTRAIT", "LBL_SLOTNAME"],
    &[
        "LBL_SLOTNAME",
        "LBL_ATKL",
        "LBL_ATKR",
        "LBL_TOHITL",
        "LBL_TOHITR",
        "LBL_TOHIT",
        "LBL_DAMAGE",
        "LBL_BACK1",
        "LBL_ATTACKMOD",
        "LBL_DAMTEXT",
        "LBL_DEF",
        "LBL_DEF_TEXT",
        "LBL_DEF_BACK",
        SWAP,
        "BTN_PREVNPC",
        "BTN_NEXTNPC",
    ],
);

/// What is there only while he chooses something.
const CHOICE: Both<&[&str]> =
    Both(&["LB_DESC", "BTN_EQUIP", "LBL_CANTEQUIP", "LBL_SELECTTITLE"], &["LB_DESC", "BTN_EQUIP", "LBL_CANTEQUIP"]);

const LIST: &str = "LB_ITEMS";

/// The numbers of a character in K1, which make room for the reason why he can't wear something.
const NUMBERS: [&str; 10] = [
    "LBL_ATKL",
    "LBL_ATKR",
    "LBL_DEF",
    "LBL_TOHITL",
    "LBL_TOHITR",
    "LBL_VITALITY",
    "LBL_ATTACK_INFO",
    "LBL_DEF_INFO",
    "LBL_TOHIT",
    "LBL_DAMAGE",
];

/// Texts by their places in the table of all texts.
mod texts {
    pub const NONE: u32 = 363;
    pub const CANCEL: u32 = 1581;
    pub const CLOSE: u32 = 1582;
    pub const CHOOSE: u32 = 38154;
    pub const NOTHING_FITS: u32 = 42345;
    pub const REFUSED: u32 = 38450;
    pub const UNPAIRED: u32 = 42271;
    /// Only in K2.
    pub const LOCKED: u32 = 125_554;
}

fn view(person: &PersonView, slot: u8) -> Option<&PlaceView> {
    person.places.iter().find(|place| place.slot == slot)
}

/// What the list offers for a place: nothing, what is worn, and what else fits (K1 0x006b9470).
fn rows(ui: &Ui, menu: &MenuView, place: &PlaceView) -> Vec<ListRow> {
    let hides = ui.program.settings.feedback.hide_unequippable;
    let nothing = ListRow { item: None, fit: Fit::Fits, is_worn: false };
    let worn = place.worn.iter().map(|item| ListRow { item: Some(item.clone()), fit: Fit::Fits, is_worn: true });
    let others = place.choices.iter().filter(|choice| !hides || choice.fit != Fit::Refused).filter_map(|choice| {
        let item = menu.items.iter().find(|item| item.object == choice.item)?;
        Some(ListRow { item: Some(item.clone()), fit: choice.fit, is_worn: false })
    });
    std::iter::once(nothing).chain(worn).chain(others).collect()
}

fn show_rows(ui: &mut Ui, rows: &[ListRow]) -> Option<usize> {
    let shown: Vec<Row> = rows
        .iter()
        .map(|row| {
            let state = if row.fit == Fit::Fits { ItemState::Usual } else { ItemState::Refused };
            match &row.item {
                None => {
                    let look = RowLook::Item { icon: "inone".into(), count: 0, state };
                    Row::new(&*ui.string(texts::NONE)).looking(look)
                }
                Some(item) if row.is_worn => item::worn_row(ui, item, state),
                Some(item) => item::row(ui, item, state),
            }
        })
        .collect();
    ui.list(LIST, &shown)
}

/// What a hand does. The numbers are green when something makes them better than the weapon alone (K1 0x006b9970).
fn show_hand(ui: &mut Ui, [damage, attack]: [&str; 2], hand: Option<&HandView>) {
    let Some(hand) = hand else {
        ui.text(damage, "");
        ui.text(attack, "");
        return;
    };
    let [least, most] = hand.damage;
    ui.text(damage, if least == 0 { String::new() } else { format!("{least}-{most}") });
    ui.text(attack, if hand.attack > 0 { format!("+{}", hand.attack) } else { hand.attack.to_string() });
    let color = |is_raised| if is_raised { color::OWNED } else { color::PLAIN };
    ui.color(damage, color(hand.is_damage_raised));
    ui.color(attack, color(hand.is_attack_raised));
}

fn show_numbers(ui: &mut Ui, person: &PersonView) {
    show_hand(ui, ["LBL_ATKR", "LBL_TOHITR"], Some(&person.right_hand));
    show_hand(ui, ["LBL_ATKL", "LBL_TOHITL"], person.left_hand.as_ref());
    ui.text("LBL_DEF", person.defence.value.to_string());
    if ui.has("LBL_VITALITY") {
        people::show_points(ui, "LBL_VITALITY", person);
    }
}

/// Fills the places with what is in them.
fn show_places(ui: &mut Ui, person: &PersonView) {
    let icon = |slot| view(person, slot)?.worn.as_ref().map(|item| item.icon.as_str());
    for place in places(ui) {
        let label = format!("LBL_INV_{}", place.tag);
        let place_view = view(person, place.slot);
        let is_taken = place_view.is_some_and(|place| place.is_taken);
        match icon(place.slot) {
            Some(icon) => ui.picture(&label, icon),
            None if is_taken => {
                ui.picture(&label, icon(hands(place.slot)[0]).unwrap_or_default());
                ui.alpha(&label, 0.25);
            }
            None => ui.picture(&label, &format!("i{}{}", if person.is_droid { "d" } else { "" }, place.icon)),
        }
        let name = ui.string(place.names[usize::from(person.is_droid)]);
        let worn = place_view.and_then(|place| place.worn.as_ref()).map(|item| ui.words(&item.name));
        let spoken = worn.map_or_else(|| name.to_string(), |worn| format!("{name}: {worn}"));
        let button = format!("BTN_INV_{}", place.tag);
        ui.name(&button, spoken);
        if place_view.is_some_and(|place| place.is_locked) {
            ui.frame(&button, Frame { plain: color::REFUSED, strength: 1.0, lit: color::LIT });
        }
    }
    if ui.has("LBL_PORTRAIT") {
        ui.picture("LBL_PORTRAIT", &person.portrait);
    }
}

impl Equipment {
    /// The page while the player looks at the places.
    fn look_around(&mut self, ui: &mut Ui, person: &PersonView) {
        let game = ui.game;
        ui.of_game(CHOICE).iter().for_each(|tag| ui.hide(tag));
        let close = ui.string(texts::CLOSE);
        ui.text("BTN_BACK", close);
        show_numbers(ui, person);
        show_places(ui, person);

        let lit = ui.entered().and_then(|tag| tag.strip_prefix("BTN_INV_"));
        let lit = PLACES.iter().find(|place| lit == Some(place.tag)).filter(|_| !ui.is_first);
        let slot = lit.map(|place| place.slot).or(ui.habits.slot).unwrap_or(BODY);
        ui.habits.slot = Some(slot);
        let place = PLACES.iter().find(|place| place.slot == slot).unwrap_or(&PLACES[5]);
        if ui.is_first {
            ui.activate(&format!("BTN_INV_{}", place.tag));
        }
        let name = ui.string(place.names[usize::from(person.is_droid)]);
        ui.text("LBL_SLOTNAME", name);
        let Some(place_view) = view(person, slot) else { return };
        let rows = rows(ui, &game.menu, place_view);
        show_rows(ui, &rows);
        ui.disable(LIST);

        if places(ui).iter().any(|place| ui.pressed(&format!("BTN_INV_{}", place.tag))) {
            self.begin(ui, person, place_view, rows);
        }
        if ui.has(SWAP) {
            self.show_buttons_of_k2(ui, person);
        }
    }

    /// At home K2 leads to everybody who is there, and elsewhere it lets the leader swap his weapons (K2 0x008abb30, 0x008aaea0,
    /// 0x008ab060).
    fn show_buttons_of_k2(&mut self, ui: &mut Ui, person: &PersonView) {
        self.rest = (self.rest - ui.seconds).max(0.0);
        if ui.game.menu.is_home {
            ui.hide(SWAP);
            let name = ui.string(people::CHANGE);
            for (button, step) in NEIGHBOURS {
                ui.name(button, name.clone());
                if ui.pressed(button) {
                    self.people.step(ui, step);
                }
            }
            return;
        }
        NEIGHBOURS.iter().for_each(|(button, _)| ui.hide(button));
        if ui.pressed(SWAP) {
            ui.command(Command::Item(ItemCommand::SwitchWeapons(person.object)));
            self.rest = REST;
        }
        if self.rest > 0.0 {
            ui.disable(SWAP);
        }
    }

    /// Opens the list for a place, or says why not (K1 0x006b8eb0, K2 0x008abe70).
    fn begin(&mut self, ui: &mut Ui, person: &PersonView, place: &PlaceView, rows: Vec<ListRow>) {
        let locked = place.is_locked.then_some(texts::LOCKED);
        let refusal = locked.or(place.refusal).or_else(|| (rows.len() == 1).then_some(texts::NOTHING_FITS));
        if let Some(refusal) = refusal {
            let refusal = ui.string(refusal);
            return ui.tell(refusal);
        }
        let row = usize::from(place.worn.is_some());
        ui.activate(LIST);
        ui.choose(LIST, row);
        self.has_chosen = true;
        self.choice = Some(Choice {
            slot: place.slot,
            person: person.object,
            before: place.worn.clone(),
            left: view(person, hands(place.slot)[1]).and_then(|place| place.worn.clone()),
            rows,
            lit: row,
            tried: row,
            has_left_off: false,
        });
        ui.teach(lessons::EQUIP);
    }

    /// The page while the player chooses from the list. Returns the choice as long as it goes on.
    fn choose(&mut self, ui: &mut Ui, mut choice: Choice, person: &PersonView) -> Option<Choice> {
        for place in places(ui) {
            ui.hide(&format!("BTN_INV_{}", place.tag));
            ui.hide(&format!("LBL_INV_{}", place.tag));
        }
        show_numbers(ui, person);
        ui.of_game(AROUND).iter().for_each(|tag| ui.hide(tag));
        let [cancel, title] = [texts::CANCEL, texts::CHOOSE].map(|text| ui.string(text));
        ui.text("BTN_BACK", cancel);
        if ui.has("LBL_SELECTTITLE") {
            people::hide(ui);
            ui.text("LBL_SELECTTITLE", title);
        }

        let is_pressed = show_rows(ui, &choice.rows).is_some();
        let chosen = ui.chosen(LIST).unwrap_or(0).min(choice.rows.len() - 1);
        let row = choice.rows[chosen].clone();
        let text = row.item.as_ref().map(|item| item::text(ui, item)).unwrap_or_default();
        ui.description("LB_DESC", text);
        if ui.action(keys::CHANGE_LEADER) && !ui.is_shift_down {
            // The key for the next leader leads through the description now (K1 0x006ba3f0).
            let line = ui.scrolled("LB_DESC");
            ui.scroll_to("LB_DESC", line + 1);
        }
        let refusal = match row.fit {
            Fit::Fits => None,
            Fit::Refused => Some(texts::REFUSED),
            Fit::Unpaired => Some(texts::UNPAIRED),
        };
        match refusal {
            Some(refusal) => {
                if ui.of_game(Both(true, false)) {
                    NUMBERS.iter().for_each(|tag| ui.hide(tag));
                }
                let refusal = ui.string(refusal);
                ui.text("LBL_CANTEQUIP", refusal);
                ui.disable("BTN_EQUIP");
            }
            None => ui.hide("LBL_CANTEQUIP"),
        }
        if mem::replace(&mut choice.lit, chosen) != chosen {
            ui.play(Sound::CLICK);
        }
        if chosen != choice.tried && row.fit == Fit::Fits {
            choice.tried = chosen;
            choice.put_on(ui, row.item.as_ref());
        }

        if is_pressed || ui.pressed("BTN_EQUIP") {
            self.end(ui, &choice);
            None
        } else if ui.goes_back("BTN_BACK") {
            if ui.wants_back() {
                ui.play(Sound::CLICK);
            }
            if choice.tried != usize::from(choice.before.is_some()) {
                choice.restore(ui);
            }
            self.end(ui, &choice);
            None
        } else {
            Some(choice)
        }
    }

    fn end(&self, ui: &mut Ui, choice: &Choice) {
        if let Some(place) = PLACES.iter().find(|place| place.slot == choice.slot) {
            ui.activate(&format!("BTN_INV_{}", place.tag));
        }
    }
}

/// Whether a weapon takes both hands.
fn needs_both_hands(ui: &mut Ui, item: &ItemView) -> bool {
    let table = ui.table("baseitems");
    table.is_some_and(|table| table.int(item.base.into(), table.column("weaponsize")) == Some(4))
}

/// The item itself, or one just like it. Items that were taken off join others of their kind.
fn find<'v>(menu: &'v MenuView, person: &'v PersonView, wanted: &ItemView) -> Option<&'v ItemView> {
    let worn = person.places.iter().filter_map(|place| place.worn.as_ref());
    let mut all = menu.items.iter().chain(worn);
    let is_alike = |item: &&ItemView| {
        (&item.name, &item.icon, item.base, &item.properties)
            == (&wanted.name, &wanted.icon, wanted.base, &wanted.properties)
    };
    all.clone().find(|item| item.object == wanted.object).or_else(|| all.find(is_alike))
}

impl Choice {
    /// Puts something into the place, or empties it. A weapon for both hands takes the left one, too, and gives it back when
    /// a smaller one follows (K1 0x006b7920).
    fn put_on(&mut self, ui: &mut Ui, item: Option<&ItemView>) {
        let game = ui.game;
        let menu = &game.menu;
        let Some(person) = menu.people.iter().find(|person| person.object == self.person) else { return };
        let creature = person.object;
        let worn = |slot| view(person, slot)?.worn.as_ref();
        let Some(item) = item else {
            ui.play(Sound::DROP);
            let [right, left] = hands(self.slot);
            if let Some(left) = worn(left).filter(|_| self.slot == right) {
                ui.command(Command::Item(ItemCommand::TakeOff { creature, item: left.object }));
                self.has_left_off = true;
            }
            if let Some(worn) = worn(self.slot) {
                ui.command(Command::Item(ItemCommand::TakeOff { creature, item: worn.object }));
            }
            return;
        };
        ui.play(Sound::EQUIP);
        if let Some(item) = find(menu, person, item) {
            ui.command(Command::Item(ItemCommand::PutOn { creature, item: item.object, slot: Some(self.slot) }));
        }
        if self.slot == hands(self.slot)[0] && needs_both_hands(ui, item) {
            self.has_left_off = self.left.is_some();
        } else {
            self.give_left_back(ui, menu, person);
        }
    }

    fn give_left_back(&mut self, ui: &mut Ui, menu: &MenuView, person: &PersonView) {
        let left = self.left.as_ref().filter(|_| mem::take(&mut self.has_left_off));
        if let Some(left) = left.and_then(|left| find(menu, person, left)) {
            let (creature, item, slot) = (person.object, left.object, Some(hands(self.slot)[1]));
            ui.command(Command::Item(ItemCommand::PutOn { creature, item, slot }));
        }
    }

    /// Puts everything back as it was before (K1 0x006ba3f0).
    fn restore(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        let Some(person) = menu.people.iter().find(|person| person.object == self.person) else { return };
        let creature = person.object;
        match &self.before {
            Some(before) => {
                if let Some(item) = find(menu, person, before) {
                    ui.command(Command::Item(ItemCommand::PutOn {
                        creature,
                        item: item.object,
                        slot: Some(self.slot),
                    }));
                }
            }
            None => {
                if let Some(worn) = view(person, self.slot).and_then(|place| place.worn.as_ref()) {
                    ui.command(Command::Item(ItemCommand::TakeOff { creature, item: worn.object }));
                }
            }
        }
        self.give_left_back(ui, menu, person);
    }
}

impl Screen for Equipment {
    fn look(&self) -> Look {
        Look {
            first: "BTN_INV_BODY",
            fleeting: &["BTN_EQUIP", "BTN_BACK", SWAP, "BTN_PREVNPC", "BTN_NEXTNPC"],
            takes_tab: true.into(),
            ..bar::look("equip")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        people::adjust(layout);
    }

    fn update(&mut self, ui: &mut Ui) {
        if bar::run(ui, Page::Equipment) {
            return;
        }
        let is_home = ui.game.menu.is_home;
        let Some(person) = self.people.person(ui) else {
            bar::leave(ui, "BTN_BACK");
            return;
        };
        if ui.has(SWAP) {
            foot::show(ui, person);
        }
        // The choice is for this one only, but in K2 somebody else can take the lead meanwhile.
        if let Some(choice) = self.choice.take().filter(|choice| choice.person == person.object) {
            self.choice = self.choose(ui, choice, person);
        } else {
            self.look_around(ui, person);
            if self.choice.is_none() {
                let is_key = ui.action(keys::CHANGE_LEADER) && !ui.is_shift_down;
                match ui.game() {
                    Game::K1 => _ = self.people.choose(ui),
                    // K2 0x008aed10.
                    Game::K2 if is_key && is_home => self.people.step(ui, 1),
                    Game::K2 if is_key => people::lead(ui, 1),
                    Game::K2 => {}
                }
                bar::leave(ui, "BTN_BACK");
            }
        }
        if ui.of_game(Both(true, false)) && !is_home && self.has_chosen {
            // K1 0x006b5b60 hides the arrows with the list and never shows them again.
            ui.hide("BTN_CHARLEFT");
            ui.hide("BTN_CHARRIGHT");
        }
    }
}
