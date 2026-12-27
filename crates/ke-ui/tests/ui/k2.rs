//! What the player does on the screens of K2, where they aren't those of K1.

use std::sync::Arc;

use ke_frame::{
    Activity, Command, DrawItem, FigureView, ItemCommand, ItemView, LoadingView, MenuView, ProgramCommand, StageView,
    SwoopFitting, SwoopPart, SwoopSlot, SwoopWorkshopView, TitleView, VisitView, Words,
};
use ke_ui::front::{Loading, MainMenu, Movies, Music, Options, Saves};
use ke_ui::places::SwoopWorkshop;
use ke_ui::{Input, PadButton, Sound, Track};

use crate::player::Player;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const RIGHT: u8 = 0xCD;

/// Every page of the options that K2 has in another form than K1, and the buttons that lead to it.
const PAGES: [&[&str]; 8] = [
    &[],
    &["BTN_GAMEPLAY"],
    &["BTN_GAMEPLAY", "BTN_MOUSE"],
    &["BTN_FEEDBACK"],
    &["BTN_AUTOPAUSE"],
    &["BTN_GRAPHICS"],
    &["BTN_GRAPHICS", "BTN_ADVANCED"],
    &["BTN_SOUND"],
];

fn loading(size: [u32; 2]) -> Player {
    let mut player = Player::k2(MainMenu::default(), size);
    player.view.loading = Some(LoadingView { picture: Some("load_001ebo".into()), hint: Some(1590), percent: 40 });
    player.interface.open(Loading);
    player.wait(0.0);
    player
}

/// Every screen of K2, open and filled.
pub fn every_screen() -> Vec<Player> {
    let mut players: Vec<Player> = Vec::new();
    for way in PAGES {
        let mut player = Player::k2(Options::main(), SIZE);
        way.iter().for_each(|button| player.press(button));
        players.push(player);
    }
    players.extend([
        Player::k2(MainMenu::default(), SIZE),
        Player::k2(Saves::to_load(), SIZE),
        Player::k2(Saves::to_save(), SIZE),
        Player::k2(Movies, SIZE),
        Player::k2(Music::default(), SIZE),
        loading(SIZE),
    ]);
    let mut name = Player::k2(Saves::to_save(), SIZE);
    name.press("BTN_SAVELOAD");
    players.push(name);
    players.extend([workshop(), choice_of_engines()]);
    players
}

fn choice_of_engines() -> Player {
    let mut player = workshop();
    player.press("BTN_UPGRADE31");
    player
}

/// The workshop for a swoop with a simple engine, while the party has two better ones and nothing for the other places.
fn workshop() -> Player {
    let part = |row: u8, count| SwoopPart {
        item: ItemView {
            name: Words::Own(format!("Engine {row}")),
            description: Words::Own(format!("All about {row}")),
            icon: "ii_belt_001".into(),
            count,
            ..ItemView::default()
        },
        row,
        level: row.into(),
        words: 48570,
    };
    let engine = SwoopSlot { parts: vec![part(1, 0), part(3, 2)], built_in: Some(0), is_dim: false };
    let nothing = SwoopSlot { is_dim: true, ..SwoopSlot::default() };
    let view = SwoopWorkshopView { slots: [engine, nothing.clone(), nothing] };
    let mut player = Player::k2(MainMenu::default(), SIZE);
    // The game stops the time itself while the player is there.
    (player.game.visit, player.game.paused) = (Some(Arc::new(VisitView::SwoopWorkshop(view))), true);
    player.interface.open(SwoopWorkshop::default());
    player.wait(0.0);
    player
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_screen_finds_its_controls_and_pictures() {
    // The look of a check box that isn't there, and the pictures of the workshop, which nothing in the game opens.
    let missing = [
        "0",
        "uparrow",
        "border1",
        "border2",
        "bluefill",
        "invent1",
        "invent2",
        "icon_fillbot",
        "icon_filltop",
        "lbl_bot",
        "lbl_bot2",
        "lbl_wupgradeb1",
        "lbl_wupgradeb2",
        "lbl_wupgrade",
    ];
    for player in every_screen() {
        let of_screen = if player.screen() == "swoopup" { missing.len() } else { 1 };
        player.finds_everything_but(&missing[..of_screen]);
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn whoever_cannot_see_hears_a_name_for_everything_that_can_be_used() {
    for player in every_screen() {
        player.names_everything();
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn everything_that_can_be_used_lies_on_the_display_at_every_size() {
    for mut player in every_screen() {
        player.keeps_everything_on_the_display();
    }
}

fn stage(player: &mut Player) -> StageView {
    let mut stages = player.drawing().items.into_iter().filter_map(|item| match item {
        DrawItem::Stage(view) => Some(*view),
        DrawItem::Quad(_) => None,
    });
    stages.next().expect("a stage")
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_main_menu_shows_how_far_the_story_has_come() {
    let mut player = Player::k2(MainMenu::default(), SIZE);
    assert_eq!(stage(&mut player).stage.models[0].model, "mainmenu01");
    player.view.title = TitleView { lord: 3, hero: Some(FigureView::default()) };
    player.wait(0.5);
    assert_eq!(stage(&mut player).stage.models.len(), 1, "only the last scene is for the player");
    player.view.title.lord = 4;
    player.wait(0.5);
    let models = stage(&mut player).stage.models;
    assert_eq!((&*models[0].model, models[1].turn, &*models[1].clips[0].name), ("mainmenu05", 180.0, "evil"));
    assert_eq!(models[1].clips[0].seconds, 1.0);

    for (button, screen) in [
        ("BTN_LOADGAME", "saveload"),
        ("BTN_MOVIES", "titlemovie"),
        ("BTN_MUSIC", "titlemusic"),
        ("BTN_OPTIONS", "optionsmain"),
    ] {
        player.press(button);
        assert_eq!(player.screen(), screen);
        player.key(ESCAPE);
        assert_eq!(player.screen(), "mainmenu");
    }
}

/// The names of the saves on the list, without the date.
fn listed(player: &Player) -> Vec<String> {
    player.rows("LB_GAMES").into_iter().map(|row| row.name.split('\n').next().unwrap_or_default().to_owned()).collect()
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_saves_of_one_character_are_listed_the_newest_first() {
    let mut player = Player::k2(Saves::to_load(), SIZE);
    assert_eq!((player.text("LBL_PCNAME"), listed(&player)), ("Bram".into(), vec!["3 : Second".into()]));
    let time = |player: &mut Player, hours: &str, minutes: &str| {
        player.string(48755).replace("<CUSTOM0>", hours).replace("<CUSTOM1>", minutes)
    };
    assert_eq!(player.text("LBL_TIMEPLAYED"), time(&mut player, "25", "0"));
    player.press("BTN_FILTER");
    let automatic = player.string(1593);
    assert_eq!((player.text("LBL_PCNAME"), listed(&player)), ("Zaya Tarn".into(), vec!["2 : First".into(), automatic]));
    // Two hundred thousand seconds after the first of January 2005, half past six and seven seconds.
    let date = ["Jan", "03", "2005", "14", "03", "27"];
    let date = (0..)
        .zip(date)
        .fold(player.string(49126), |text, (number, part)| text.replace(&format!("<CUSTOM{number}>"), part));
    assert_eq!(player.rows("LB_GAMES")[0].name, format!("2 : First\n{date}"));
    assert_eq!((player.text("LBL_PLANETNAME"), player.text("LBL_AREANAME")), ("Taris".into(), "Hideout".into()));
    player.press("BTN_SAVELOAD");
    assert_eq!(player.commands(), [ProgramCommand::Load { folder: "000002 - First".into() }]);
    // The keys to the sides and the shoulders of a controller do the same as the button.
    player.key(RIGHT);
    assert_eq!(player.text("LBL_PCNAME"), "Bram");
    player.act(&[Input::PadDown { button: PadButton::LeftShoulder, is_repeat: false }]);
    assert_eq!(player.text("LBL_PCNAME"), "Zaya Tarn");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn whoever_plays_sees_the_own_saves_first() {
    let mut player = Player::k2(MainMenu::default(), SIZE);
    player.view.activity = Activity::Playing;
    let save_as = |player: &mut Player, hero: &str| {
        player.game.menu = Arc::new(MenuView { hero: hero.into(), ..MenuView::default() });
        player.interface.open(Saves::to_save());
        player.wait(0.0);
        (player.text("LBL_PCNAME"), listed(player))
    };
    let new = player.string(1590);
    // The automatic save can't be replaced.
    assert_eq!(save_as(&mut player, "Zaya Tarn"), ("Zaya Tarn".into(), vec![new.clone(), "2 : First".into()]));
    assert_eq!(player.text("LBL_SCREENSHOT"), new);
    assert_eq!(player.find("BTN_DELETE").map(|button| button.is_disabled), Some(true));
    assert_eq!(save_as(&mut player, "Nobody yet"), ("Nobody yet".into(), vec![new]));
    player.interface.open(Saves::to_load());
    player.wait(0.0);
    let nothing = player.string(128_527);
    assert_eq!((listed(&player).len(), player.text("LBL_SCREENSHOT")), (0, nothing));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_size_of_the_picture_stays_during_a_game() {
    let mut player = Player::k2(Options::graphics(), SIZE);
    player.press("BTN_RESOLUTION");
    assert_eq!(player.screen(), "optresolution");
    let mut player = Player::k2(Options::graphics(), SIZE);
    player.view.activity = Activity::Playing;
    player.press("BTN_RESOLUTION");
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(115_761)));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_movies_come_without_the_credits() {
    let mut player = Player::k2(Movies, SIZE);
    let always = player.rows("LB_MOVIES").len();
    player.view.movies = ["permov02", "permov01"].map(str::to_owned).to_vec();
    player.view.seen_movies = player.view.movies.iter().cloned().collect();
    player.wait(0.0);
    assert_eq!(player.rows("LB_MOVIES").len(), always + 2);
    let count = player.text("LBL_UNLOCKED_VALUE");
    assert!(count.starts_with(&format!("{} / ", always + 2)), "{count}");
    player.press_row("LB_MOVIES", 0);
    assert!(matches!(&player.commands()[..], [ProgramCommand::PlayMovie { name }] if name.starts_with("permov")));
    assert_eq!(player.output.track, Some(Track::default()), "the menu's music has ended");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn music_is_heard_where_the_player_has_been() {
    let mut player = Player::k2(Music::default(), SIZE);
    let known = player.rows("LB_MUSIC").len();
    assert_eq!(player.text("LBL_TRACKNUM"), format!("1/{known}"));
    assert_eq!(player.output.track, Some(Track::default()), "nothing plays by itself");
    player.view.known_music = 0b110;
    player.wait(0.0);
    assert!(player.rows("LB_MUSIC").len() > known);

    let playing = |player: &Player| {
        let track = player.output.track.clone().expect("the page has the music");
        (track.name.is_some(), track.number, track.is_looping, player.text("LBL_TRACKNAME"))
    };
    let title = |player: &Player, row: usize| player.rows("LB_MUSIC")[row].name.clone();
    player.press("BTN_PLAY");
    let first = title(&player, 0);
    assert_eq!(playing(&player), (true, 1, false, first));
    // The next one follows by itself, also behind the last.
    player.view.ended_music = Some(1);
    player.wait(0.0);
    let second = title(&player, 1);
    assert_eq!(playing(&player), (true, 2, false, second.clone()));
    player.press("BTN_LOOP");
    player.view.ended_music = Some(2);
    player.wait(0.0);
    assert_eq!(playing(&player), (true, 2, true, second));
    player.press("BTN_STOP");
    assert_eq!(playing(&player), (false, 2, true, String::new()));
    let last = player.rows("LB_MUSIC").len() - 1;
    player.press_row("LB_MUSIC", last);
    player.press("BTN_NEXT");
    assert_eq!((playing(&player).3, player.text("LBL_TRACKNUM")), (title(&player, 0), format!("1/{}", last + 1)));

    player.key(ESCAPE);
    assert_eq!(player.output.track, None, "the menu has its own music");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_swoop_gets_better_parts() {
    let mut player = workshop();
    let shown = |player: &Player| ["LBL_SLOTNAME", "LBL_PROPERTY"].map(|tag| player.text(tag));
    assert_eq!((player.screen(), shown(&player)), ("swoopup".into(), [String::new(), String::new()]));
    let [level, accelerator, none] = [48570, 48554, 363].map(|text| player.string(text));
    player.point_at("BTN_UPGRADE31");
    assert_eq!(shown(&player), ["Engine 1".into(), format!("{level} 1")]);
    player.point_at("BTN_UPGRADE32");
    assert_eq!(shown(&player), [accelerator, String::new()]);

    player.press("BTN_UPGRADE31");
    assert_eq!([player.find("BTN_ASSEMBLE"), player.find("BTN_UPGRADE31")], [None, None]);
    assert_eq!(player.text("LB_ITEMS"), format!("{none}|Engine 1|Engine 3"));
    player.point_at_row("LB_ITEMS", 2);
    assert_eq!(player.text("LB_DESC"), "All about 3");
    player.click();
    assert_eq!(shown(&player), ["Engine 3".into(), format!("{level} 3")]);
    // The old one is in the pack now, and one of the two others is left there.
    player.press("BTN_UPGRADE31");
    assert_eq!(player.text("LB_ITEMS"), format!("{none}|Engine 3|Engine 1"));
    player.key(ESCAPE);
    assert_eq!(shown(&player)[0], "Engine 3", "nothing was chosen");
    assert_eq!(player.output.commands, [], "nothing has happened yet");

    player.sounds();
    player.press("BTN_ASSEMBLE");
    assert!(player.sounds().contains(&Sound::UPGRADE));
    let parts = [SwoopFitting { row: 3, is_in: true }, SwoopFitting::default(), SwoopFitting::default()];
    assert_eq!(player.output.commands, [Command::Item(ItemCommand::UpgradeSwoop(parts))]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn an_engine_that_was_taken_out_again_still_counts() {
    let mut player = workshop();
    player.press("BTN_UPGRADE31");
    player.press_row("LB_ITEMS", 0);
    player.press("BTN_ASSEMBLE");
    let engine = SwoopFitting { row: 1, is_in: false };
    let parts = [engine, SwoopFitting::default(), SwoopFitting::default()];
    assert_eq!(player.output.commands, [Command::Item(ItemCommand::UpgradeSwoop(parts))]);

    let mut player = workshop();
    player.press("BTN_BACK");
    assert_eq!(player.output.commands, [Command::Item(ItemCommand::Close)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_player_of_k2_chooses_the_look() {
    crate::front::the_player_chooses_the_look(Player::k2(Options::main(), SIZE));
}
