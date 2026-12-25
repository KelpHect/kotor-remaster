//! Paints the screens of the front end for a person to look at.

use ke_frame::LoadingView;
use ke_ui::front::{Credits, Loading, MainMenu, Saves};

use crate::player::Player;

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
