//! Paints screens for a person to look at.

use ke_frame::LoadingView;
use ke_rules::ClassId;
use ke_ui::front::{Credits, KeyMapping, Loading, MainMenu, Movies, Music, Options, Resolution, Saves};
use ke_ui::menu::{self, Abilities, Character, Equipment, Inventory, Journal, Map, Messages, Style};
use ke_ui::{Ability, AbilityState, Input, ItemState, Look, PadButton, Row, RowLook, Screen, Ui};

use crate::creation::Making;
use crate::party;
use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;
use crate::{k2_menu, k2_places, k2_play, pazaak, places, play, reach};

const SIZE: [u32; 2] = [1024, 768];

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn main_menu() {
    for size in [[800, 600], [1024, 768], [1280, 720], [1920, 1080], [2560, 1440], [3440, 1440]] {
        Player::k1(MainMenu::default(), size).show("main-menu");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn options() {
    for size in [[1920, 1080], [3840, 2160]] {
        let mut player = Player::k1(MainMenu::default(), size);
        player.press("BTN_OPTIONS");
        player.press("BTN_GAMEPLAY");
        player.show("options-gameplay");
    }
    let mut player = Player::k1(MainMenu::default(), SIZE);
    player.press("BTN_OPTIONS");
    player.show("options");
    for page in ["GAMEPLAY", "FEEDBACK", "AUTOPAUSE", "GRAPHICS", "SOUND"] {
        player.press(&format!("BTN_{page}"));
        player.show(&format!("options-{}", page.to_lowercase()));
        let more: &[&str] = match page {
            "GAMEPLAY" => &["BTN_KEYMAP", "BTN_MOUSE"],
            "GRAPHICS" => &["BTN_RESOLUTION", "BTN_ADVANCED"],
            "SOUND" => &["BTN_ADVANCED"],
            _ => &[],
        };
        for button in more {
            player.press(button);
            player.show(&format!("options-{}-{}", page.to_lowercase(), button[4..].to_lowercase()));
            player.key(0x01);
        }
        player.press("BTN_BACK");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn saves() {
    let mut player = Player::k1(Saves::to_load(), SIZE);
    player.show("saves-load");
    player.press("BTN_DELETE");
    player.show("saves-delete");
    let mut player = Player::k1(Saves::to_save(), SIZE);
    player.show("saves-save");
    player.press("BTN_SAVELOAD");
    player.write("Upper City");
    player.show("saves-name");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn movies_credits_and_loading() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    player.press("BTN_MOVIES");
    player.show("movies");
    let mut player = Player::k1(Credits::default(), SIZE);
    player.wait(1.5);
    player.show("credits");
    let mut player = Player::k1(MainMenu::default(), SIZE);
    player.view.loading = Some(LoadingView { picture: Some("load_end_m01aa".into()), hint: Some(38104), percent: 40 });
    player.interface.open(Loading);
    player.show("loading");
}

/// The screens at the smallest size of the original and without a pointer, to lay beside pictures of another engine.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn screens_without_a_pointer() {
    const SMALL: [u32; 2] = [640, 480];
    Player::k1(MainMenu::default(), SMALL).show("plain-mainmenu");
    Player::k1(Options::main(), SMALL).show("plain-optionsmain");
    for (steps, page) in ["optgameplay", "optfeedback", "optautopause", "optgraphics", "optsound"].iter().enumerate() {
        let mut player = Player::k1(Options::main(), SMALL);
        for _ in 0..steps {
            player.key(0xD0);
        }
        player.key(0x1C);
        assert_eq!(player.screen(), *page);
        player.show(&format!("plain-{page}"));
    }
    Player::k1(KeyMapping::default(), SMALL).show("plain-optkeymapping");
    Player::k1(Resolution, SMALL).show("plain-optresolution");
    Player::k1(Saves::to_load(), SMALL).show("plain-saveload");
    let mut player = Player::k1(Movies, SMALL);
    player.view.seen_movies = player.view.movies.iter().cloned().collect();
    player.wait(0.0);
    player.show("plain-titlemovie");
}

fn in_menu(screen: impl Screen + 'static, size: [u32; 2]) -> Player {
    Player::with(Shipped::k1(), screen, size, party::game(party::menu()), Scenery::default())
}

/// Every page of the menu of a running game, with a made-up party.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn menu_of_a_running_game() {
    for size in [[640, 480], [1920, 1080]] {
        let mut player = in_menu(Equipment::default(), size);
        player.show("menu-equip");
        player.press("BTN_INV_WEAP_R");
        player.show("menu-equip-list");
        player.point_at_row("LB_ITEMS", 3);
        player.show("menu-equip-refused");
        let mut player = in_menu(Inventory::default(), size);
        player.show("menu-inventory");
        player.point_at_row("LB_ITEMS", 4);
        player.show("menu-inventory-row");
        let mut player = in_menu(Character::default(), size);
        player.show("menu-character");
        let mut player = in_menu(Abilities::default(), size);
        player.show("menu-skills");
        player.press("BTN_POWERS");
        player.show("menu-powers");
        player.press("BTN_FEATS");
        player.show("menu-feats");
        let mut player = in_menu(Messages, size);
        player.show("menu-talk");
        player.press("BTN_SHOW");
        player.show("menu-notices");
        let mut player = in_menu(Journal::default(), size);
        player.show("menu-journal");
        player.press("BTN_SWAPTEXT");
        player.show("menu-journal-ended");
        player.press("BTN_QUESTITEMS");
        player.show("menu-quest-items");
        let mut player = in_menu(Map::default(), size);
        player.show("menu-map");
        player.press("BTN_PRTYSLCT");
        player.show("menu-party");
        player.point_at("BTN_NPC2");
        player.show("menu-party-lit");
        let mut player = in_menu(menu::Options::default(), size);
        player.show("menu-options");
        let mut player = in_menu(Style::new(&party::hero()), size);
        player.show("menu-style");
    }
}

/// A page of the running game with rows that tests made up.
struct Page {
    layout: &'static str,
    list: &'static str,
    rows: Vec<Row>,
}

impl Screen for Page {
    fn look(&self) -> Look {
        Look { layout: self.layout, parts: &["top"], first: self.list, backdrop: Some("back"), ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.list(self.list, &self.rows);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn rows_with_pictures() {
    let thing = |name: &str, icon: &str, count, state| {
        Row::new(name).looking(RowLook::Item { icon: icon.into(), count, state })
    };
    let rows = vec![
        thing("A belt", "ii_belt_001", 1, ItemState::Usual),
        thing("Something in a syringe", "ii_adrnaline_001", 12, ItemState::New),
        thing("A mask that this character can't wear", "ii_brthmsk_001", 1, ItemState::Refused),
        thing("Much of something", "ii_datapad_001", 250, ItemState::Usual),
        thing("More of it", "ii_belt_003", 2, ItemState::Usual),
    ];
    Player::k1(Page { layout: "inventory", list: "LB_ITEMS", rows }, SIZE).show("rows-items");
    let chain = |abilities: &[(&str, AbilityState)]| {
        let ability = |(icon, state): &(&str, AbilityState)| Ability {
            name: (*icon).into(),
            icon: (*icon).into(),
            state: *state,
        };
        Row::default().looking(RowLook::Chain(abilities.iter().map(ability).collect()))
    };
    use AbilityState::{Available, Chosen, Known, OutOfReach, Plain};
    let rows = vec![
        chain(&[("i_flurry01", Known), ("i_flurry02", Chosen), ("i_flurry03", Available)]),
        chain(&[("i_flurry02", Known), ("i_flurry01", Available), ("i_flurry03", OutOfReach)]),
        chain(&[("i_flurry03", Plain), ("i_flurry02", OutOfReach)]),
        Row::new("A skill").looking(RowLook::Skill("isk_persuade".into())),
    ];
    Player::k1(Page { layout: "abilities", list: "LB_ABILITY", rows }, SIZE).show("rows-abilities");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn places_and_games() {
    for (name, mut player) in places::pages().into_iter().chain(pazaak::pages()) {
        for size in [[1280, 720], [2560, 1440]] {
            player.size = size;
            player.wait(0.0);
            player.show(name);
        }
    }
}

/// Every text is two thirds longer than in English.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn long_translations() {
    let long = || Shipped::k1().with_longer_texts(0.66);
    Player::of(long(), MainMenu::default(), SIZE).show("long-main-menu");
    let mut player = Player::of(long(), Options::main(), SIZE);
    player.show("long-options");
    player.press("BTN_GAMEPLAY");
    player.show("long-options-gameplay");
    let mut player = Player::of(long(), Saves::to_load(), SIZE);
    player.press("BTN_DELETE");
    player.show("long-saves-delete");
}

/// The pages of K2 at the sizes it was made for, and larger.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn pages_of_k2() {
    for size in [[800, 600], [1024, 768], [2560, 1440]] {
        Player::k2(Options::main(), size).show("k2-options");
        Player::k2(Options::gameplay(), size).show("k2-options-gameplay");
        Player::k2(Options::feedback(), size).show("k2-options-feedback");
        Player::k2(MainMenu::default(), size).show("k2-main-menu");
        Player::k2(Saves::to_load(), size).show("k2-saves");
        let mut player = Player::k2(Saves::to_save(), size);
        player.show("k2-saves-save");
        player.press("BTN_FILTER");
        player.press_row("LB_GAMES", 1);
        player.press("BTN_SAVELOAD");
        player.show("k2-saves-replace");
        player.press("BTN_CANCEL");
        player.press_row("LB_GAMES", 0);
        player.press("BTN_SAVELOAD");
        player.show("k2-saves-name");
        let mut player = Player::k2(Movies, size);
        player.view.movies = ["permov01", "permov02", "permov03", "permov04"].map(str::to_owned).to_vec();
        player.view.seen_movies = player.view.movies.iter().cloned().collect();
        player.wait(0.0);
        player.show("k2-movies");
        let mut player = Player::k2(Music::default(), size);
        player.view.known_music = 0xFFFF;
        player.press_row("LB_MUSIC", 2);
        player.press("BTN_LOOP");
        player.press("BTN_PLAY");
        player.show("k2-music");
        let mut player = Player::k2(MainMenu::default(), size);
        let picture = Some("load_201tel".into());
        player.view.loading = Some(LoadingView { picture, hint: Some(1591), percent: 40 });
        player.interface.open(Loading);
        player.show("k2-loading");
    }
}

/// Everything that can be on the display in K2.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn display_of_k2() {
    for size in [[800, 600], [1024, 768], [2560, 1440]] {
        for (name, mut player) in k2_play::every_display(size) {
            player.show(&format!("k2-play-{name}"));
        }
    }
}

/// Every place that the player visits in K2.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn places_of_k2() {
    for size in [[800, 600], [1024, 768], [2560, 1440]] {
        for (name, mut player) in k2_places::every_page(size) {
            player.show(&format!("k2-{name}"));
        }
        for (name, mut player) in pazaak::pages_of_k2(size) {
            player.show(&format!("k2-{name}"));
        }
    }
}

/// Every page of the menu of a running game of K2.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn menu_of_a_running_game_of_k2() {
    for size in [[800, 600], [1024, 768], [2560, 1440]] {
        for (name, mut player) in k2_menu::every_page(size) {
            player.show(&format!("k2-menu-{name}"));
        }
    }
}

/// The pages of a new character of K2, and those of a new level.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn creation_of_k2() {
    for size in [[800, 600], [1024, 768], [2560, 1440]] {
        let mut making = Making::in_k2(size);
        for (name, button) in STEPS {
            making.player.show(&format!("k2-creation-{name}"));
            making.press(button);
        }
        making.player.show("k2-creation-steps-name");
        let mut making = Making::in_k2(size);
        making.press("BTN_SEL2");
        making.press("QUICK_CHAR_BTN");
        making.player.show("k2-creation-quick");
        // The levels of a guardian and then of a master.
        let mut making = Making::in_k2(size).before_a_level(ClassId(3), 10);
        making.press("BTN_LEVELUP");
        making.player.show("k2-level");
    }
}

/// Displays of every shape that people have, from the smallest one that counts to the largest.
const SIZES: [[u32; 2]; 5] = [[1280, 720], [1920, 1080], [3840, 2160], [3440, 1440], [5120, 1440]];

/// A page at every size, with small and with large letters, and once for somebody with a controller.
fn show_everywhere(name: &str, player: &mut Player) {
    let usual = player.size;
    for size in SIZES {
        player.size = size;
        for percent in [100, 75, 150] {
            player.view.settings.feedback.interface_size = percent;
            player.wait(0.0);
            player.show(&if percent == 100 { name.to_owned() } else { format!("{name}-at-{percent}") });
        }
    }
    player.view.settings.feedback.interface_size = 100;
    player.size = usual;
    player.wait(0.0);
}

fn show_all(game: &str, pages: Vec<Player>) {
    for (number, mut player) in pages.into_iter().enumerate() {
        let name = format!("every-{game}-{number:02}-{}", player.screen());
        show_everywhere(&name, &mut player);
        player.act(&[Input::PadDown { button: PadButton::RightTrigger, is_repeat: false }]);
        player.size = SIZES[0];
        player.wait(0.0);
        player.show(&format!("{name}-pad"));
    }
}

/// The way through the pages of a new character, which are the same in both games: a page, and the button that leads on.
const STEPS: [(&str, &str); 17] = [
    ("figures", "BTN_SEL5"),
    ("ways", "CUST_CHAR_BTN"),
    ("steps", "BTN_STEPNAME1"),
    ("portrait", "BTN_ACCEPT"),
    ("steps-portrait", "BTN_STEPNAME2"),
    ("abilities", "BTN_RECOMMENDED"),
    ("abilities-chosen", "BTN_ACCEPT"),
    ("steps-abilities", "BTN_STEPNAME3"),
    ("skills", "BTN_RECOMMENDED"),
    ("skills-chosen", "BTN_ACCEPT"),
    ("steps-skills", "BTN_STEPNAME4"),
    ("feats-granted", "BTN_OK"),
    ("feats", "BTN_RECOMMENDED"),
    ("feats-recommended", "BTN_OK"),
    ("feats-chosen", "BTN_ACCEPT"),
    ("steps-feats", "BTN_STEPNAME5"),
    ("name", "END_BTN"),
];

fn show_creation(game: &str, mut making: Making) {
    for (name, button) in STEPS {
        show_everywhere(&format!("every-{game}-new-{name}"), &mut making.player);
        making.press(button);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn the_size_of_the_interface() {
    for mut player in [Player::k1(Options::feedback(), SIZE), Player::k2(Options::feedback(), SIZE)] {
        let last = player.rows("LB_OPTIONS").len() - 1;
        player.point_at_row("LB_OPTIONS", last);
        player.show(&format!("interface-size-{last}"));
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_of_k1_at_every_size() {
    let displays = play::every_display();
    show_all("k1", reach::pages_of_k1().into_iter().chain(displays).collect());
    show_creation("k1", Making::at_the_figures(SIZE));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_of_k2_at_every_size() {
    let displays = k2_play::every_display(SIZE).into_iter().map(|(_, player)| player);
    show_all("k2", reach::pages_of_k2().into_iter().chain(displays).collect());
    show_creation("k2", Making::in_k2(SIZE));
}
