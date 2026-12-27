//! What the player does in the front end of K1, and what comes of it.

use ke_frame::{Activity, DrawItem, KeySetting, LoadingView, ProgramCommand, Settings};
use ke_ui::front::{Credits, KeyMapping, Loading, MainMenu, Movies, Options, Resolution, Saves};
use ke_ui::{Input, Node, PadButton, Role, Sound};

use crate::player::Player;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const ENTER: u8 = 0x1C;
const E: u8 = 0x12;
const PAUSE: u8 = 0xC5;
const RIGHT: u8 = 0xCD;
const DOWN: u8 = 0xD0;

/// Every page of the options and the buttons that lead to it.
const PAGES: [&[&str]; 9] = [
    &[],
    &["BTN_GAMEPLAY"],
    &["BTN_GAMEPLAY", "BTN_MOUSE"],
    &["BTN_FEEDBACK"],
    &["BTN_AUTOPAUSE"],
    &["BTN_GRAPHICS"],
    &["BTN_GRAPHICS", "BTN_ADVANCED"],
    &["BTN_SOUND"],
    &["BTN_SOUND", "BTN_ADVANCED"],
];

fn options(way: &[&str]) -> Player {
    let mut player = Player::k1(Options::main(), SIZE);
    for button in way {
        player.press(button);
    }
    player
}

/// Every screen of the front end, open and filled.
pub fn every_screen() -> Vec<Player> {
    let mut players: Vec<Player> = PAGES.iter().map(|way| options(way)).collect();
    players.extend([
        Player::k1(MainMenu::default(), SIZE),
        Player::k1(KeyMapping::default(), SIZE),
        Player::k1(Resolution, SIZE),
        Player::k1(Saves::to_load(), SIZE),
        Player::k1(Saves::to_save(), SIZE),
        Player::k1(Movies, SIZE),
        Player::k1(Credits::default(), SIZE),
    ]);
    let mut question = Player::k1(Saves::to_load(), SIZE);
    question.press("BTN_DELETE");
    let mut name = Player::k1(Saves::to_save(), SIZE);
    name.press("BTN_SAVELOAD");
    let mut loading = Player::k1(MainMenu::default(), SIZE);
    loading.view.loading = Some(LoadingView::default());
    loading.interface.open(Loading);
    loading.wait(0.0);
    players.extend([question, name, loading]);
    players
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_screen_finds_its_controls_and_pictures() {
    let screens = every_screen();
    for player in &screens {
        // Placeholders in the layout for the pictures of a save.
        player.finds_everything_but(&["screen", "georgem"]);
    }
    let mut layouts: Vec<String> = screens.iter().map(Player::screen).collect();
    layouts.sort();
    layouts.dedup();
    assert_eq!(layouts.len(), 18, "{layouts:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_cannot_see_hears_a_name_for_everything_that_can_be_used() {
    for player in every_screen() {
        player.names_everything();
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everything_that_can_be_used_lies_on_the_display_at_every_size() {
    for mut player in every_screen() {
        player.keeps_everything_on_the_display();
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_main_menu_leads_everywhere() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    for hidden in ["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT", "LBL_LUCAS", "LBL_BW"] {
        assert_eq!(player.find(hidden), None);
    }
    let stages = |player: &mut Player| {
        let items = player.drawing().items;
        items.into_iter().filter_map(|item| if let DrawItem::Stage(view) = item { Some(view) } else { None }).collect()
    };
    let before: Vec<_> = stages(&mut player);
    assert_eq!((before.len(), &*before[0].stage.models[0].model), (1, "mainmenu"));
    player.wait(0.25);
    let after: Vec<_> = stages(&mut player);
    assert_eq!(after[0].stage.models[0].clips[0].seconds, 0.25);

    for (button, screen) in [("BTN_LOADGAME", "saveload"), ("BTN_MOVIES", "titlemovie"), ("BTN_OPTIONS", "optionsmain")]
    {
        player.press(button);
        assert_eq!(player.screen(), screen);
        player.key(ESCAPE);
        assert_eq!(player.screen(), "mainmenu");
    }
    player.press("BTN_NEWGAME");
    player.press("BTN_EXIT");
    assert_eq!(player.commands(), [ProgramCommand::NewGame, ProgramCommand::Quit]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_keys_go_through_a_menu() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    let active = |player: &Player| player.nodes().into_iter().find(|node| node.is_active).map(|node| node.tag);
    assert_eq!(active(&player).as_deref(), Some("BTN_NEWGAME"));
    for expected in ["BTN_LOADGAME", "BTN_MOVIES", "BTN_OPTIONS"] {
        player.key(DOWN);
        assert_eq!(active(&player).as_deref(), Some(expected));
    }
    player.key(ENTER);
    assert_eq!(player.screen(), "optionsmain");
    // Back on the menu the same button is active.
    player.key(ESCAPE);
    assert_eq!(active(&player).as_deref(), Some("BTN_OPTIONS"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_check_has_a_setting_of_its_own() {
    let mut seen = Vec::new();
    for way in PAGES {
        let mut player = options(way);
        let before = checks(&player);
        for number in 0..before.len() {
            press_check(&mut player, number);
            let after = checks(&player);
            for (other, (now, was)) in after.iter().zip(&before).enumerate() {
                assert_eq!(now.is_on != was.is_on, other == number, "{} changes {}", before[number].name, was.name);
            }
            if player.find("BTN_CANCEL").is_none() {
                assert!(!seen.contains(&player.view.settings), "{} does nothing new", before[number].name);
                seen.push(player.view.settings.clone());
            }
            press_check(&mut player, number);
        }
        assert_eq!(player.view.settings, Settings::default());
    }
    assert_eq!(seen.len(), 5 + 9 + 6 + 3 + 1, "checks on pages that change settings at once");
}

/// The check boxes of a page, in controls of their own or in the rows of a list, whose last row is no check.
fn checks(player: &Player) -> Vec<Node> {
    let is_check = |node: &Node| node.is_on.is_some() && !node.name.starts_with("Interface Size");
    player.nodes().into_iter().filter(is_check).collect()
}

fn press_check(player: &mut Player, number: usize) {
    let check = &checks(player)[number];
    if check.role == Role::Row { player.press_row(&check.tag, number) } else { player.press(&check.tag) }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_first_settings_show_on_the_pages() {
    let on = |way: &[&str]| -> Vec<bool> { checks(&options(way)).iter().filter_map(|node| node.is_on).collect() };
    // Level up, mouse look, automatic saves, reversed minigames, movement in combat.
    assert_eq!(on(PAGES[1]), [false, false, true, false, true]);
    // Without the equipment, tutorials, subtitles, map, numbers, summary, no quick menu, small letters, tooltips.
    assert_eq!(on(PAGES[3]), [false, true, true, true, true, true, false, false, true]);
    // End of a round, enemy, mine, party, action menu, target.
    assert_eq!(on(PAGES[4]), [false, true, true, true, false, true]);
    // Frame buffer effects, soft shadows, V-Sync.
    assert_eq!(on(PAGES[6]), [true, false, true]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_lit_option_is_explained() {
    for way in PAGES {
        let mut player = options(way);
        let list = if player.find("LB_DETAILS").is_some() { "LB_DETAILS" } else { "LB_DESC" };
        assert!(!player.text(list).is_empty(), "{way:?} explains nothing when it opens");
        let mut explained = Vec::new();
        for node in player.nodes().into_iter().filter(|node| node.role == Role::Toggle || node.role == Role::Slider) {
            player.point_at(&node.tag);
            explained.push(player.text(list));
        }
        let count = explained.len();
        explained.sort();
        explained.dedup();
        assert_eq!(explained.len(), count, "{way:?} explains two options with the same words");
    }

    // A control without an explanation leaves the one before (K1 0x006e69a0). The arrows belong to the value between them
    // (0x0040c1e0).
    let mut player = options(PAGES[1]);
    player.point_at("BTN_DIFFICULTY");
    let difficulty = player.text("LB_DESC");
    player.point_at("CB_AUTOSAVE");
    let before = player.text("LB_DESC");
    player.point_at("BTN_BACK");
    assert_eq!((player.text("LB_DESC"), before), (player.string(38038), player.string(38038)));
    player.point_at("BTN_DIFFLEFT");
    assert_eq!(player.text("LB_DESC"), difficulty);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_choice_stops_at_both_ends() {
    let mut player = options(PAGES[1]);
    let names = [42335, 42336, 42337].map(|name| player.string(name));
    assert_eq!(player.text("BTN_DIFFICULTY"), names[1]);
    player.press("BTN_DIFFRIGHT");
    assert_eq!((player.text("BTN_DIFFICULTY"), player.view.settings.gameplay.difficulty), (names[2].clone(), 2));
    assert_eq!(player.find("BTN_DIFFRIGHT"), None);
    player.press("BTN_DIFFLEFT");
    player.press("BTN_DIFFLEFT");
    assert_eq!((player.text("BTN_DIFFICULTY"), player.view.settings.gameplay.difficulty), (names[0].clone(), 0));
    assert_eq!(player.find("BTN_DIFFLEFT"), None);
    // The keys to the sides do the same while the value itself is active.
    let mut player = options(PAGES[1]);
    player.key(RIGHT);
    assert_eq!(player.view.settings.gameplay.difficulty, 2);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_slider_follows_the_pointer_and_the_keys() {
    let mut player = options(PAGES[7]);
    let place = player.find("SLI_MUSIC").expect("a slider").place;
    let (width, middle) = (place.max.x - place.min.x, (place.min.y + place.max.y) / 2.0);
    let at = |part: f32| Input::PointerMoved(ke_math::Vec2::new(place.min.x + part * width, middle));
    // The thumb stands at 85.
    player.act(&[at(0.84), Input::ButtonDown, at(0.25), Input::ButtonUp]);
    assert_eq!(player.view.settings.sound.music, 25);
    // Beside the thumb a click moves it by one.
    player.act(&[at(0.9), Input::ButtonDown, Input::ButtonUp]);
    assert_eq!(player.view.settings.sound.music, 26);
    player.key(RIGHT);
    assert_eq!(player.view.settings.sound.music, 27);
    assert_eq!(player.view.settings.sound.voices, 85);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_advanced_pages_keep_nothing_when_they_are_cancelled() {
    let mut player = options(PAGES[6]);
    player.press("CB_VSYNC");
    player.press("BTN_ANTIALIASRIGHT");
    player.press("BTN_CANCEL");
    assert_eq!((player.screen().as_str(), &player.view.settings), ("optgraphics", &Settings::default()));
    player.press("BTN_ADVANCED");
    assert_eq!(player.find("CB_VSYNC").and_then(|check| check.is_on), Some(true));
    player.press("CB_VSYNC");
    player.press("BTN_ANTIALIASRIGHT");
    player.press("BTN_BACK");
    let graphics = &player.view.settings.graphics;
    assert_eq!((graphics.vertical_sync, graphics.antialiasing), (false, 2));
    assert_eq!(player.commands().len(), 1);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_button_for_the_defaults_leaves_other_pages_alone() {
    let mut player = options(PAGES[1]);
    player.press("CB_AUTOSAVE");
    player.press("BTN_BACK");
    player.press("BTN_FEEDBACK");
    player.press_row("LB_OPTIONS", 3);
    assert!(!player.view.settings.feedback.mini_map);
    player.press("BTN_DEFAULT");
    assert!(player.view.settings.feedback.mini_map && !player.view.settings.gameplay.auto_save);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_size_of_the_window_is_chosen_from_a_list() {
    let mut player = options(PAGES[5]);
    player.press("BTN_RESOLUTION");
    assert_eq!(player.rows("LB_RESOLUTIONS")[1].name, "1280 x 720");
    player.press_row("LB_RESOLUTIONS", 2);
    // One click only chooses.
    assert_eq!(player.screen(), "optresolution");
    player.press("BTN_OK");
    let graphics = &player.view.settings.graphics;
    assert_eq!((graphics.full_screen, graphics.window), (false, [1920, 1080]));
    player.press("BTN_RESOLUTION");
    player.press_row("LB_RESOLUTIONS", 0);
    player.press("BTN_CANCEL");
    assert!(!player.view.settings.graphics.full_screen);
    player.press("BTN_RESOLUTION");
    player.point_at_row("LB_RESOLUTIONS", 0);
    player.click();
    player.click();
    assert_eq!(player.screen(), "optgraphics");
    assert!(player.view.settings.graphics.full_screen);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_save_is_shown_and_loaded() {
    let mut player = Player::k1(Saves::to_load(), SIZE);
    assert_eq!(player.rows("LB_GAMES").len(), 3);
    // The first save of the player's own has the number 2 and is called 1.
    let named = [("<CUSTOM0>", "1"), ("<CUSTOM1>", "2"), ("<CUSTOM2>", "1"), ("<CUSTOM3>", "First")];
    let expected = named.iter().fold(player.string(48519), |text, (place, value)| text.replace(place, value));
    assert_eq!(player.rows("LB_GAMES")[1].name, expected);
    let expected = player.string(1593) + &player.string(48205).replace("<CUSTOM0>", "1").replace("<CUSTOM1>", "6");
    assert_eq!(player.rows("LB_GAMES")[0].name, expected);
    assert_eq!((player.text("LBL_PLANETNAME"), player.text("LBL_AREANAME")), ("Manaan".into(), "East Central".into()));
    // Pointing at a row is not enough.
    player.point_at_row("LB_GAMES", 1);
    assert_eq!(player.text("LBL_PLANETNAME"), "Manaan");
    player.click();
    assert_eq!((player.text("LBL_PLANETNAME"), player.text("LBL_AREANAME")), ("Taris".into(), "Hideout".into()));
    player.press("BTN_SAVELOAD");
    assert_eq!(player.commands(), [ProgramCommand::Load { folder: "000002 - First".into() }]);
    player.wait(1.0);
    player.point_at_row("LB_GAMES", 2);
    player.click();
    player.click();
    assert_eq!(player.commands(), [ProgramCommand::Load { folder: "000003 - Second".into() }]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_is_asked_before_a_game_is_lost() {
    let mut player = Player::k1(Saves::to_load(), SIZE);
    player.view.activity = Activity::Playing;
    player.press("BTN_SAVELOAD");
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(32155)));
    player.press("BTN_CANCEL");
    assert_eq!((player.screen(), player.commands()), ("saveload".into(), vec![]));
    player.press("BTN_SAVELOAD");
    player.press("BTN_OK");
    assert_eq!(player.commands(), [ProgramCommand::Load { folder: "000001 - AUTOSAVE".into() }]);

    player.press_row("LB_GAMES", 2);
    player.press("BTN_DELETE");
    player.key(ESCAPE);
    player.press("BTN_DELETE");
    player.press("BTN_OK");
    assert_eq!(player.commands(), [ProgramCommand::DeleteSave { folder: "000003 - Second".into() }]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn without_saves_there_is_nothing_to_load() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    player.view.saves.clear();
    player.press("BTN_LOADGAME");
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(42491)));
    assert_eq!(player.find("BTN_CANCEL"), None);
    player.press("BTN_OK");
    assert_eq!(player.screen(), "mainmenu");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_game_is_saved_under_a_name() {
    let mut player = Player::k1(Saves::to_save(), SIZE);
    // The automatic save can't be replaced.
    assert_eq!(player.rows("LB_GAMES").len(), 3);
    assert_eq!(player.find("BTN_DELETE").map(|button| button.is_disabled), Some(true));
    player.press("BTN_SAVELOAD");
    let typed = |player: &Player| player.find("EDITBOX").and_then(|text| text.value).unwrap_or_default();
    player.write("My/save_is far too long");
    assert_eq!(typed(&player), "My/save_is far t");
    player.key(0x0E);
    player.press("BTN_OK");
    assert_eq!(player.commands(), [ProgramCommand::Save { folder: None, name: "My/save_is far ".into() }]);

    player.press_row("LB_GAMES", 1);
    player.press("BTN_SAVELOAD");
    assert_eq!(player.text("LB_MESSAGE"), player.string(1591));
    player.press("BTN_OK");
    assert_eq!(typed(&player), "First");
    player.key(ENTER);
    let folder = Some("000002 - First".into());
    assert_eq!(player.commands(), [ProgramCommand::Save { folder, name: "First".into() }]);

    player.press("BTN_SAVELOAD");
    player.press("BTN_OK");
    player.press("BTN_CANCEL");
    assert_eq!((player.screen(), player.commands()), ("saveload".into(), vec![]));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_question_takes_the_pointer_to_the_safe_answer_and_back() {
    let mut player = Player::k1(Saves::to_load(), SIZE);
    player.point_at("BTN_DELETE");
    let before = player.find("BTN_DELETE").expect("a button").place;
    player.click();
    let cancel = player.find("BTN_CANCEL").expect("a button").place;
    let pointer = player.output.pointer.take().expect("a pointer that moved");
    assert_eq!((pointer - (cancel.min + cancel.max) / 2.0).length().floor(), 0.0);
    // So a second click declines.
    player.click();
    assert_eq!((player.screen(), player.commands()), ("saveload".into(), vec![]));
    assert_eq!(player.output.pointer, Some((before.min + before.max) / 2.0));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_question_is_as_large_as_its_text() {
    let mut player = Player::k1(Saves::to_load(), SIZE);
    player.press("BTN_DELETE");
    let [short, buttons] = ["LB_MESSAGE", "BTN_OK"].map(|tag| player.find(tag).expect("a part").place);
    assert!(short.max.y <= buttons.min.y);
    player.key(ESCAPE);
    player.view.activity = Activity::Playing;
    player.press("BTN_SAVELOAD");
    let long = player.find("LB_MESSAGE").expect("a text").place;
    assert!(long.max.y - long.min.y > short.max.y - short.min.y);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn movies_are_listed_once_they_were_seen() {
    let mut player = Player::k1(Movies, SIZE);
    assert_eq!(player.text("LB_MOVIES"), player.string(47918));
    player.view.seen_movies = ["03", "01a"].map(str::to_owned).into();
    player.wait(0.0);
    let rows = player.rows("LB_MOVIES");
    assert_eq!(rows.len(), 3);
    player.press_row("LB_MOVIES", 1);
    let first = player.commands();
    player.press_row("LB_MOVIES", 2);
    let second = player.commands();
    let played = [first, second].concat();
    let expected = ["01a", "03"].map(|name| ProgramCommand::PlayMovie { name: name.into() });
    assert_eq!(played, expected, "in the order of the table");
    player.press_row("LB_MOVIES", 0);
    assert_eq!(player.screen(), "credits");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_credits_fade_from_name_to_name_and_roll_up_at_the_end() {
    // The strongest letter on the display.
    let strength = |player: &mut Player| {
        let quads = player.drawing().items.into_iter();
        let letters = quads.filter_map(|item| match item {
            DrawItem::Quad(quad) if quad.color[..3] != [255; 3] => Some(quad.color[3]),
            _ => None,
        });
        letters.max().unwrap_or(0)
    };
    let mut player = Player::k1(Credits::default(), SIZE);
    let first = player.text("LB_CREDITS");
    player.wait(0.5);
    assert_eq!(strength(&mut player), 128);
    player.wait(1.0);
    assert_eq!(strength(&mut player), 255);
    player.wait(2.0);
    assert_eq!(strength(&mut player), 128);
    player.wait(1.0);
    assert_eq!((strength(&mut player), player.text("LB_CREDITS")), (0, first.clone()));
    player.wait(1.0);
    assert_ne!(player.text("LB_CREDITS"), first);

    let mut seconds = 5.5;
    while player.screen() == "credits" && seconds < 1000.0 {
        player.wait(1.0);
        seconds += 1.0;
    }
    // Fifteen texts of five seconds and one of 305 seconds for its height, of which one page less is rolled.
    assert!((300.0..380.0).contains(&seconds), "{seconds}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn escape_ends_the_credits() {
    for key in [ESCAPE, ENTER] {
        let mut player = Player::k1(MainMenu::default(), SIZE);
        player.press("BTN_MOVIES");
        player.press_row("LB_MOVIES", 0);
        player.key(key);
        assert_eq!(player.screen(), "titlemovie");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_action_gets_the_next_key_that_is_pressed() {
    let mut player = Player::k1(KeyMapping::default(), SIZE);
    let forward = player.rows("LST_EventList")[0].name.clone();
    player.press_row("LST_EventList", 0);
    player.sounds();
    // Escape goes back to the old key.
    player.key(ESCAPE);
    assert_eq!((player.screen().as_str(), player.sounds()), ("optkeymapping", vec![Sound::CLICK]));
    // This key can't be given to an action.
    player.press_row("LST_EventList", 0);
    player.sounds();
    player.key(PAUSE);
    assert_eq!(player.sounds(), [Sound::ERROR]);
    player.key(E);
    assert_eq!(player.sounds(), [Sound::CLICK]);
    // The next letter means nothing any more.
    player.key(0x10);
    player.press("BTN_Accept");
    assert_eq!(player.commands().len(), 1);
    let keys = &player.view.settings.keys;
    assert_eq!(keys.iter().filter(|setting| setting.key == Some(E)).count(), 1, "{forward}: {keys:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_key_is_taken_from_the_action_that_had_it() {
    let mut player = Player::k1(KeyMapping::default(), SIZE);
    // The second action, to walk backwards, has S.
    player.press_row("LST_EventList", 0);
    player.key(0x1F);
    player.press("BTN_Accept");
    let mut keys: Vec<Option<u8>> = player.view.settings.keys.iter().map(|KeySetting { key, .. }| *key).collect();
    keys.sort();
    assert_eq!(keys, [None, Some(0x1F)]);

    player.interface.open(KeyMapping::default());
    player.wait(0.0);
    player.press("BTN_Default");
    player.press("BTN_Cancel");
    assert_eq!(player.view.settings.keys.len(), 2);
    player.interface.open(KeyMapping::default());
    player.wait(0.0);
    player.press("BTN_Default");
    player.press("BTN_Accept");
    assert_eq!(player.view.settings.keys, []);
}

/// K2 0x00900940, 0x00901150, 0x00901590.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_keys_of_k2_are_changed_in_the_same_way() {
    let mut player = Player::k2(KeyMapping::default(), SIZE);
    let rows = player.rows("LST_EventList").len();
    assert!(rows > 5, "{rows}");
    // Backwards has S. Walking forwards takes it.
    player.press_row("LST_EventList", 0);
    player.key(0x1F);
    player.press("BTN_Accept");
    let mut keys: Vec<Option<u8>> = player.view.settings.keys.iter().map(|KeySetting { key, .. }| *key).collect();
    keys.sort();
    assert_eq!(keys, [None, Some(0x1F)]);
    player.interface.open(KeyMapping::default());
    player.wait(0.0);
    player.press("BTN_Default");
    player.press("BTN_Accept");
    assert_eq!(player.view.settings.keys, []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_key_mappings_have_three_pages() {
    let mut player = Player::k1(KeyMapping::default(), SIZE);
    let mut pages = Vec::new();
    for button in ["BTN_Filter_Move", "BTN_Filter_Game", "BTN_Filter_Mini"] {
        player.press(button);
        pages.push(player.text("LST_EventList"));
    }
    assert!(pages.iter().all(|page| !page.is_empty()));
    assert!(pages[0] != pages[1] && pages[1] != pages[2]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_loading_screen_stays_as_long_as_something_is_loaded() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    player.view.loading = Some(LoadingView { picture: None, hint: Some(38104), percent: 40 });
    player.interface.open(Loading);
    player.wait(0.0);
    assert_eq!(player.text("LBL_HINT"), player.string(38104));
    assert_eq!(player.find("PB_PROGRESS").and_then(|bar| bar.value).as_deref(), Some("40 / 100"));
    let before = player.drawing();
    player.view.loading = Some(LoadingView { picture: Some("load_end_m01aa".into()), hint: Some(38104), percent: 40 });
    assert_ne!(player.drawing(), before);
    player.view.loading = None;
    player.wait(0.0);
    assert_eq!(player.screen(), "mainmenu");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_controller_is_enough() {
    let mut player = Player::k1(MainMenu::default(), SIZE);
    let press = |player: &mut Player, buttons: &[PadButton]| {
        for button in buttons {
            player.act(&[Input::PadDown { button: *button, is_repeat: false }]);
        }
    };
    press(&mut player, &[PadButton::Down, PadButton::A, PadButton::Down, PadButton::X]);
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(1592)));
    press(&mut player, &[PadButton::A]);
    assert_eq!(player.commands(), [ProgramCommand::DeleteSave { folder: "000002 - First".into() }]);
    press(&mut player, &[PadButton::B, PadButton::Down, PadButton::Down, PadButton::A]);
    assert_eq!(player.screen(), "optionsmain");
    // The explanation of the samples is too long for its box.
    press(&mut player, &[PadButton::Down, PadButton::Down, PadButton::Down, PadButton::A]);
    player.press("BTN_ADVANCED");
    let top = |player: &Player| player.rows("LB_DESC")[0].place.min.y;
    let before = top(&player);
    press(&mut player, &[PadButton::ScrollDown, PadButton::ScrollDown]);
    assert!(top(&player) < before - 30.0);
}

/// The page of the graphics has a check that the originals don't have. It lies below the others, on nothing else.
pub fn the_player_chooses_the_look(mut player: Player) {
    player.press("BTN_GRAPHICS");
    let check = player.find("CB_REMASTER").expect("the content for it is there");
    assert_eq!((check.name.as_str(), check.is_on), ("Remaster", Some(false)));
    let overlaps = |node: &&Node| node.tag != check.tag && !node.place.intersection(&check.place).is_empty();
    assert_eq!(player.nodes().iter().find(overlaps).map(|node| node.tag.clone()), None);
    player.press("CB_REMASTER");
    assert!(player.view.settings.graphics.remaster);
    // Its edges are smooth in any case, so the row for that is about the size of the drawing.
    player.press("BTN_ADVANCED");
    player.press("BTN_ANTIALIASRIGHT");
    assert_eq!(player.find("BTN_ANTIALIAS").map(|button| button.name), Some("Full Size".into()));
    player.press("BTN_BACK");
    let graphics = &player.view.settings.graphics;
    assert_eq!((graphics.drawing_size, graphics.antialiasing), (1, 0));
    player.press("BTN_DEFAULT");
    assert!(!player.view.settings.graphics.remaster);
    player.view.has_remaster = false;
    player.act(&[]);
    assert_eq!(player.find("CB_REMASTER"), None);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_of_k1_chooses_the_look() {
    the_player_chooses_the_look(options(PAGES[0]));
}
