use ke_formats::Game;
use ke_frame::Command;

use super::{Abilities, Character, Equipment, Inventory, Journal, Map, Messages, Options, PartySelection, foot};
use crate::{Adjust, Both, Look, PadButton, Sound, Ui, keys};

/// A page of the menu, in the order of the buttons at the top. In K2 the choice of companions has the place of the messages,
/// to which a button of the journal leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Page {
    Equipment,
    Inventory,
    Character,
    Abilities,
    Messages,
    Journal,
    Map,
    Options,
}

/// What the bar has for a page.
struct Tab {
    page: Page,
    button: &'static str,
    /// The label under the button that shows the picture.
    picture: &'static str,
    /// What it is called, by its place in the table of all texts.
    name: Both<u32>,
}

/// K1 0x00627980, K2 0x00754ed0.
const TABS: [Tab; 8] = [
    Tab { page: Page::Equipment, button: "BTN_EQU", picture: "LBLH_EQU", name: Both(48219, 31387) },
    Tab { page: Page::Inventory, button: "BTN_INV", picture: "LBLH_INV", name: Both(48220, 48621) },
    Tab { page: Page::Character, button: "BTN_CHAR", picture: "LBLH_CHA", name: Both(48225, 48782) },
    Tab { page: Page::Abilities, button: "BTN_ABI", picture: "LBLH_ABI", name: Both(48224, 48623) },
    Tab { page: Page::Messages, button: "BTN_MSG", picture: "LBLH_MSG", name: Both(48223, 48625) },
    Tab { page: Page::Journal, button: "BTN_JOU", picture: "LBLH_JOU", name: Both(48218, 48627) },
    Tab { page: Page::Map, button: "BTN_MAP", picture: "LBLH_MAP", name: Both(48221, 32181) },
    Tab { page: Page::Options, button: "BTN_OPT", picture: "LBLH_OPT", name: Both(48222, 1584) },
];

/// What the pages have in common: the bar, what lies behind them, and that the game waits. In K2 Tab leads to the next leader
/// on all of them.
pub(super) fn look(layout: &'static str) -> Look {
    let takes_tab = Both(false, true);
    Look { layout, parts: &["top"], backdrop: Some("back"), stops_game: true, takes_tab, ..Look::default() }
}

/// Lets the buttons of the bar be lit only while the pointer is over them.
pub(super) fn adjust(layout: &mut Adjust) {
    for tab in &TABS {
        layout.fleeting(tab.button);
    }
}

impl Page {
    /// Opens the menu at this page.
    pub fn open(self, ui: &mut Ui) {
        ui.play(Sound::OPEN);
        self.show(ui);
    }

    fn show(self, ui: &mut Ui) {
        ui.command(Command::ShowPage(Some(self as u8)));
        match self {
            Self::Equipment => ui.open(Equipment::default()),
            Self::Inventory => ui.open(Inventory::default()),
            Self::Character => ui.open(Character::default()),
            Self::Abilities => ui.open(Abilities::default()),
            Self::Messages if ui.of_game(Both(true, false)) => ui.open(Messages),
            Self::Messages => ui.open(PartySelection::page()),
            Self::Journal => ui.open(Journal::default()),
            Self::Map => ui.open(Map::default()),
            Self::Options => ui.open(Options::default()),
        }
    }
}

/// The page that the key belongs to that the player has just pressed (K1 0x00621210).
pub fn page_of_key(ui: &Ui) -> Option<Page> {
    TABS.iter().find(|tab| ui.action(keys::FIRST_PAGE + tab.page as usize)).map(|tab| tab.page)
}

/// Shows the bar over a page, and goes to another page or out of the menu when the player asks for it there or with a key.
/// Says whether the page closes.
pub(super) fn run(ui: &mut Ui, page: Page) -> bool {
    for tab in &TABS {
        let name = ui.string(tab.name);
        let explanation = ui.with_key(&name, keys::FIRST_PAGE + tab.page as usize);
        ui.name(tab.button, name);
        ui.tooltip(tab.button, explanation);
    }
    ui.light(TABS[page as usize].picture);
    // K1 0x00624c60.
    if ui.game.menu.items.iter().any(|item| item.is_new) {
        ui.pulse("LBLH_INV");
    }
    if ui.game.menu.quests.quests.iter().any(|quest| quest.is_new) {
        ui.pulse("LBLH_JOU");
    }

    let pressed = TABS.iter().find(|tab| ui.pressed(tab.button)).map(|tab| tab.page);
    let key = page_of_key(ui);
    // The keys to the pages beside this one go around (0x0062ccd0, 0x0062cdf0).
    let next = if ui.action(keys::PAGE_BEFORE) || ui.pad_pressed(PadButton::LeftShoulder) {
        Some(TABS[(page as usize + TABS.len() - 1) % TABS.len()].page)
    } else if ui.action(keys::PAGE_AFTER) || ui.pad_pressed(PadButton::RightShoulder) {
        Some(TABS[(page as usize + 1) % TABS.len()].page)
    } else {
        pressed.or(key).filter(|next| *next != page)
    };
    if let Some(next) = next {
        next.show(ui);
        ui.close();
        return true;
    }
    let [before, after] = [TABS.len() - 1, 1].map(|step| TABS[(page as usize + step) % TABS.len()].name);
    for (button, name) in [(PadButton::LeftShoulder, before), (PadButton::RightShoulder, after)] {
        let name = ui.string(name);
        ui.hint(button, name);
    }
    if key == Some(page) {
        close(ui);
        return true;
    }
    if ui.game() == Game::K2 {
        foot::run(ui, page);
    }
    false
}

/// Leads out of the menu when the player presses a button or the key for going back. Says whether he did.
pub(super) fn leave(ui: &mut Ui, button: &str) -> bool {
    let leaves = ui.goes_back(button);
    if leaves {
        close(ui);
    }
    leaves
}

/// Closes the menu (K1 0x0062cba0).
pub(super) fn close(ui: &mut Ui) {
    ui.play(Sound::CLOSE);
    ui.command(Command::ShowPage(None));
    ui.close();
}
