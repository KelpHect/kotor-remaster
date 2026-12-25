//! What the player does in the menu of a running game of K2, where its pages aren't those of K1.

use std::sync::Arc;

use ke_frame::{Command, ItemCommand, MenuView, PartyCommand};
use ke_ui::Screen;
use ke_ui::menu::{Abilities, Character, Equipment, Inventory, Journal, Map, Messages, Options, PartySelection};

use crate::party::{self, DROID, FRIEND, HERO, PISTOL, STAFF};
use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const TAB: u8 = 0x0F;
const LEFT: u8 = 0xCB;
const RIGHT: u8 = 0xCD;

fn open_with(page: impl Screen + 'static, menu: MenuView, size: [u32; 2]) -> Player {
    let mut game = party::game(menu);
    game.map.as_mut().expect("a map").picture = Some("lbl_map201tel".into());
    let mut player = Player::with(Shipped::k2(), page, size, game, Scenery::default());
    assert_eq!(player.orders(), [Command::SetPaused(true)]);
    player
}

fn open(page: impl Screen + 'static) -> Player {
    open_with(page, party::menu_of_k2(), SIZE)
}

/// Every page of the menu, open and filled, with a name for its picture.
pub fn every_page(size: [u32; 2]) -> Vec<(&'static str, Player)> {
    fn page(size: [u32; 2], page: impl Screen + 'static, buttons: &[&str]) -> Player {
        let mut player = open_with(page, party::menu_of_k2(), size);
        buttons.iter().for_each(|button| player.press(button));
        player
    }
    let at_home = MenuView { is_home: true, ..party::menu_of_k2() };
    let mut choice = page(size, PartySelection::page(), &[]);
    choice.point_at("BTN_NPC11");
    vec![
        ("equip", page(size, Equipment::default(), &[])),
        ("equip-list", page(size, Equipment::default(), &["BTN_INV_WEAP_R2"])),
        ("equip-home", open_with(Equipment::default(), at_home, size)),
        ("inventory", page(size, Inventory::default(), &[])),
        ("character", page(size, Character::default(), &[])),
        ("skills", page(size, Abilities::default(), &[])),
        ("powers", page(size, Abilities::default(), &["BTN_POWERS"])),
        ("feats", page(size, Abilities::default(), &["BTN_FEATS"])),
        ("companions", page(size, PartySelection::page(), &[])),
        ("companions-lit", choice),
        ("talk", page(size, Messages, &["BTN_DIALOG"])),
        ("notices", page(size, Messages, &["BTN_FEEDBACK"])),
        ("fights", page(size, Messages, &["BTN_COMBAT"])),
        ("effects", page(size, Messages, &["BTN_EFFECTS"])),
        ("journal", page(size, Journal::default(), &[])),
        ("map", page(size, Map::default(), &[])),
        ("options", page(size, Options::default(), &[])),
    ]
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_finds_its_controls_and_pictures() {
    let pages = every_page(SIZE);
    for (_, player) in &pages {
        player.finds_everything_but(&["po_no"]);
        player.names_everything();
    }
    let mut layouts: Vec<String> = pages.iter().map(|(_, player)| player.screen()).collect();
    layouts.sort();
    layouts.dedup();
    assert_eq!(layouts.len(), 9, "{layouts:?}");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_lies_on_the_display() {
    for (_, mut player) in every_page(SIZE) {
        player.keeps_everything_on_the_display();
    }
}

fn menu(player: &mut Player) -> &mut MenuView {
    Arc::make_mut(&mut player.game.menu)
}

/// The words of the box on top of the page. Closes it.
fn told(player: &mut Player) -> String {
    assert_eq!(player.screen(), "confirm");
    let text = player.text("LB_MESSAGE");
    player.press("BTN_OK");
    text
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_bar_leads_to_the_companions_and_the_journal_to_the_messages() {
    let mut player = open(Equipment::default());
    for (number, (button, layout)) in (1..).zip([
        ("BTN_INV", "inventory"),
        ("BTN_CHAR", "character"),
        ("BTN_ABI", "abilities"),
        ("BTN_MSG", "partyselection"),
        ("BTN_JOU", "journal"),
        ("BTN_MAP", "map"),
        ("BTN_OPT", "optionsingame"),
    ]) {
        player.press(button);
        assert_eq!(player.screen(), layout);
        assert_eq!(player.orders()[0], Command::ShowPage(Some(number)));
    }
    player.press("BTN_JOU");
    player.press("BTN_MESSAGES");
    assert_eq!(player.screen(), "messages");
    player.key(ESCAPE);
    assert_eq!(player.screen(), "journal");
    player.key(ESCAPE);
    assert_eq!(player.interface.open_layouts().count(), 0);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_foot_of_every_page_says_whom_it_is_about_and_who_else_is_there() {
    let lead = |member| [Command::Lead { member }];
    for (name, mut player) in every_page(SIZE) {
        let classes = [353, 47998].map(|class| player.string(class));
        assert_eq!(["LBL_TOP_CLASS1", "LBL_TOP_CLASS2"].map(|tag| player.text(tag)), classes, "{name}");
        assert_eq!(player.text("LBL_CHARNAME"), "Kell Vorn", "{name}");
        player.orders();
        player.press("BTN_CHANGE3");
        if name.starts_with("companions") {
            let text = player.string(119_903);
            assert_eq!(told(&mut player), text);
        } else {
            assert_eq!(player.orders(), lead(DROID), "{name}");
        }
    }
    let mut player = open(Map::default());
    player.key(TAB);
    assert_eq!(player.orders(), lead(FRIEND));
    // The page follows whoever leads.
    player.game.party.swap(0, 1);
    player.wait(0.0);
    assert_eq!(player.text("LBL_CHARNAME"), "Dav");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_button_shows_only_one_kind_of_things() {
    let mut player = open(Inventory::default());
    assert_eq!(player.rows("LB_ITEMS").len(), 11);
    for (button, things) in [
        ("BTN_DATAPADS", "Note with a number on it"),
        ("BTN_ARMOR", "Robe of a pupil (Equipped)|Belt with a hook|Plate that weighs a lot|Robe of a knight"),
        ("BTN_USEABLE", "Something in a syringe"),
        ("BTN_QUESTS", "Note with a number on it"),
        ("BTN_MISC", ""),
    ] {
        player.press(button);
        assert_eq!(player.text("LB_ITEMS"), things, "{button}");
    }
    // The keys to the sides go around.
    player.key(RIGHT);
    assert_eq!(player.rows("LB_ITEMS").len(), 11);
    player.key(RIGHT);
    player.key(RIGHT);
    assert_eq!(player.rows("LB_ITEMS").len(), 5, "weapons");
    player.key(LEFT);
    assert_eq!(player.rows("LB_ITEMS").len(), 1, "notes");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn there_is_a_second_pair_of_weapons() {
    let mut player = open(Equipment::default());
    player.press("BTN_SWAPWEAPONS");
    assert_eq!(player.orders(), [Command::Item(ItemCommand::SwitchWeapons(HERO))]);
    let rests = |player: &Player| player.find("BTN_SWAPWEAPONS").is_some_and(|button| button.is_disabled);
    assert!(rests(&player));
    player.wait(1.1);
    assert!(!rests(&player));

    player.press("BTN_INV_WEAP_R2");
    assert_eq!((player.find("BTN_SWAPWEAPONS"), player.find("BTN_INV_BODY")), (None, None));
    player.point_at_row("LB_ITEMS", 2);
    let put_on = |item| Command::Item(ItemCommand::PutOn { creature: HERO, item, slot: Some(18) });
    assert_eq!(player.orders(), [put_on(STAFF)]);
    player.key(ESCAPE);
    assert_eq!(player.orders(), [put_on(PISTOL)]);

    let place = menu(&mut player).people[0].places.iter_mut().find(|place| place.slot == 1).expect("the body");
    place.is_locked = true;
    player.press("BTN_INV_BODY");
    let text = player.string(125_554);
    assert_eq!(told(&mut player), text);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn at_home_only_the_page_for_equipment_shows_the_others() {
    let at_home = || MenuView { is_home: true, ..party::menu_of_k2() };
    let mut player = open_with(Equipment::default(), at_home(), SIZE);
    assert_eq!(player.find("BTN_SWAPWEAPONS"), None);
    for name in ["Dav", "T9", "Kell Vorn"] {
        player.press("BTN_NEXTNPC");
        assert_eq!(player.text("LBL_CHARNAME"), name);
    }
    player.press("BTN_PREVNPC");
    assert_eq!(player.text("LBL_CHARNAME"), "T9");
    player.press("BTN_CHAR");
    assert_eq!(player.text("LBL_CHARNAME"), "Kell Vorn");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_choice_ends_when_somebody_else_takes_the_lead() {
    let mut player = open(Equipment::default());
    player.press("BTN_INV_BODY");
    assert_eq!(player.find("BTN_INV_BODY"), None);
    player.press("BTN_CHANGE2");
    player.game.party.swap(0, 1);
    player.wait(0.0);
    assert!(player.find("BTN_INV_BODY").is_some());
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_power_that_only_the_story_teaches_stays_a_secret() {
    let mut player = open(Abilities::default());
    player.press("BTN_POWERS");
    player.press_row("LB_ABILITY", 4);
    let secret = player.string(125_555);
    assert_eq!((player.text("LBL_NAME"), player.text("LBL_TOTALVAL")), (secret, "--".into()));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn being_as_light_or_as_dark_as_one_can_be_is_told_on_the_sheet() {
    let mut player = open(Character::default());
    let [light, dark] = [114_161, 114_164].map(|text| player.string(text));
    assert_eq!(player.text("LBL_FORCEMASTERY"), light);
    menu(&mut player).people[0].alignment = 0;
    player.wait(0.0);
    assert_eq!(player.text("LBL_FORCEMASTERY"), dark);
    menu(&mut player).people[0].mastery = false;
    player.wait(0.0);
    assert_eq!(player.find("LBL_FORCEMASTERY"), None);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn messages_about_fights_and_effects_have_lists_of_their_own() {
    let mut player = open(Messages);
    let shown = |player: &Player| {
        ["LB_DIALOG", "LB_MESSAGES", "LB_COMBAT", "LB_EFFECTS_GOOD"].map(|tag| player.rows(tag).len())
    };
    assert_eq!(shown(&player), [3, 0, 0, 0]);
    player.press("BTN_FEEDBACK");
    assert_eq!(shown(&player), [0, 3, 0, 0]);
    player.key(RIGHT);
    assert_eq!(shown(&player), [0, 0, 2, 0]);
    player.press("BTN_EFFECTS");
    assert_eq!(shown(&player), [0, 0, 0, 1]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_player_chooses_two_companions_of_twelve() {
    let mut player = open(PartySelection::page());
    let free = |player: &mut Player, count: u32| format!("{count} {}", player.string(1564));
    let [add, remove] = [38455, 38456].map(|text| player.string(text));
    // The tenth has the place of the seventh once he is there, and so has the eleventh that of the fourth.
    assert_eq!((player.find("BTN_NPC10"), player.find("BTN_NPC4")), (None, None));
    let none = free(&mut player, 0);
    assert_eq!(player.text("LBL_COUNT"), none);
    // There is no room.
    player.press("BTN_NPC11");
    assert_eq!(
        (player.text("LBL_COUNT"), player.text("BTN_ACCEPT"), player.text("LBL_NPC_NAME")),
        (none, add, "Teo".into())
    );
    player.press("BTN_NPC0");
    let one = free(&mut player, 1);
    assert_eq!(player.text("LBL_COUNT"), one);
    player.press("BTN_NPC11");
    assert_eq!(player.text("BTN_ACCEPT"), remove);
    player.press("BTN_NPC7");
    let refusal = player.string(42376);
    assert_eq!(told(&mut player), refusal);
    player.orders();
    player.press("BTN_DONE");
    assert_eq!(player.orders()[0], Command::Party(PartyCommand::Choose(vec![8, 11])));

    let refused = MenuView { choice_refusal: Some(108_426), ..party::menu_of_k2() };
    let mut player = open_with(PartySelection::page(), refused, SIZE);
    player.press("BTN_NPC0");
    let refusal = player.string(108_426);
    assert_eq!(told(&mut player), refusal);
}
