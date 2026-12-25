//! The program from its start on, without a window.

use std::collections::BTreeSet;
use std::env;
use std::path::PathBuf;

use ke_formats::Game;
use ke_jobs::Background;

use super::*;
use crate::made_up::Folder;
use crate::program::Wanted;

const DISPLAY: [u32; 2] = [1280, 720];

/// Starts the program with these installs. What it keeps goes into the folder of the test.
fn start(folder: &Folder, installs: Vec<PathBuf>, change: impl FnOnce(&mut Wanted)) -> Host {
    let mut wanted = Wanted { installs, is_attended: true, ..Wanted::default() };
    change(&mut wanted);
    let folders = Folders::new(Some(&folder.0.join("data"))).expect("the folder is named");
    let workers = Background::new(2).expect("threads start");
    let program = Program::new(wanted.clone(), folders, Pace::Stepped, workers);
    Host::without_window(program, Options { wanted, ..Options::default() }, DISPLAY)
}

fn soon() -> Deadline {
    Deadline::after_seconds(60.0)
}

/// Lets some steps pass and gives the open screens and the movie.
fn after(host: &mut Host, steps: u32) -> (Vec<String>, Option<String>) {
    let now = host.screens(steps, soon()).expect("the program goes on");
    (now.open, now.movie)
}

fn showing(screens: &[&str], movie: Option<&str>) -> (Vec<String>, Option<String>) {
    (screens.iter().map(|screen| (*screen).to_owned()).collect(), movie.map(str::to_owned))
}

/// The game whose screens are open.
fn open_game(host: &mut Host) -> Option<Game> {
    host.ask(|front| front.screens.seen().game.map(|open| open.game())).expect("the screens are here")
}

const ESCAPE: u8 = 1;

#[test]
fn the_movies_come_before_the_menu_and_the_player_can_leave() {
    let folder = Folder::new("start");
    let install = folder.with_game(Game::K1);
    let mut host = start(&folder, vec![install], |_| ());
    assert_eq!(after(&mut host, 5).1.as_deref(), Some("leclogo"));
    host.key(ESCAPE, soon()).expect("the movie hears it");
    assert_eq!(after(&mut host, 0).1.as_deref(), Some("biologo"), "one key ends one movie");
    // It has ten pictures, and its last one isn't seen.
    assert_eq!(after(&mut host, 15).1.as_deref(), Some("biologo"));
    assert_eq!(after(&mut host, 10).1.as_deref(), Some("legal"));
    assert_eq!(after(&mut host, 40), showing(&["mainmenu"], None));
    assert!(!host.is_over());
    host.press("BTN_EXIT".into(), None, soon()).expect("the menu has the button");
    assert!(host.is_over());
}

#[test]
fn the_player_chooses_between_two_games() {
    let folder = Folder::new("choice");
    let installs = vec![folder.with_game(Game::K2), folder.with_game(Game::K1)];
    let mut host = start(&folder, installs.clone(), |wanted| wanted.skips_intro = true);
    assert_eq!(after(&mut host, 6), showing(&["choice"], None));
    host.press("BTN_K2".into(), None, soon()).expect("the choice has the button");
    assert_eq!(after(&mut host, 6), showing(&["mainmenu"], None));
    assert_eq!(open_game(&mut host), Some(Game::K2));

    // Somebody has said on the command line which one it is.
    let mut host = start(&folder, installs, |wanted| (wanted.skips_intro, wanted.game) = (true, Some(Game::K1)));
    assert_eq!(after(&mut host, 6), showing(&["mainmenu"], None));
    assert_eq!(open_game(&mut host), Some(Game::K1));
}

#[test]
fn without_a_game_there_is_a_message_for_a_player_only() {
    let folder = Folder::new("nothing");
    let nowhere = || vec![folder.0.join("nowhere")];
    let mut host = start(&folder, nowhere(), |_| ());
    let error = host.screens(5, soon()).expect_err("there is nothing to show");
    assert_eq!(error.to_string(), "neither game is installed");
    assert!(host.is_over());

    let mut host = start(&folder, nowhere(), |wanted| wanted.is_attended = false);
    assert_eq!(after(&mut host, 5), showing(&[], None));
    assert!(!host.is_over());

    let install = vec![folder.with_game(Game::K1)];
    let mut host = start(&folder, install, |wanted| wanted.game = Some(Game::K2));
    let error = host.screens(5, soon()).expect_err("the other game isn't there");
    assert_eq!(error.to_string(), format!("{} isn't installed", Game::K2));
}

#[test]
fn a_picture_of_a_program_without_a_window_shows_the_screen() {
    let folder = Folder::new("picture");
    let install = folder.with_game(Game::K1);
    let mut host = start(&folder, vec![install], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    let file = folder.0.join("menu.png");
    let picture = host.window_picture(file.display().to_string()).expect("the software adapter draws");
    assert_eq!([picture.width, picture.height], DISPLAY);
    assert!(std::fs::read(file).expect("the picture is there").starts_with(b"\x89PNG"));
}

/// The folder of an installed game.
fn installed(game: Game) -> PathBuf {
    let name = match game {
        Game::K1 => "KOTOR_INSTALL",
        Game::K2 => "KOTOR2_INSTALL",
    };
    env::var(name).unwrap_or_else(|_| panic!("{name} is set")).into()
}

/// Presses every button of the open screen, goes on so in every screen that opens, and comes back from it.
fn visit_screens(host: &mut Host, visited: &mut BTreeSet<String>) {
    let now = host.screens(1, soon()).expect("the program goes on");
    visited.extend(now.open.last().cloned());
    let leaves = |tag: &str| ["BTN_NEWGAME", "BTN_EXIT"].contains(&tag);
    for button in now.controls.iter().filter(|control| control.role == "button" && !control.is_disabled) {
        if leaves(&button.tag) {
            continue;
        }
        let then = host.press(button.tag.clone(), None, soon()).unwrap_or_else(|error| panic!("{error}"));
        if then.open.len() > now.open.len() && then.open.last().is_some_and(|screen| !visited.contains(screen)) {
            visit_screens(host, visited);
        }
        while after(host, 1).0.len() > now.open.len() {
            host.key(ESCAPE, soon()).expect("the screen hears it");
        }
        // A button may lead back.
        if after(host, 0).0.len() < now.open.len() {
            return;
        }
    }
}

/// From the start of the program through every screen in front of a game.
fn see_everything_before_a_game(game: Game, intro: &[&str], screens: &[&str]) {
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: None, console: false }).expect("no file");
    let folder = Folder::new(&format!("front {game}"));
    let mut host = start(&folder, vec![installed(game)], |_| ());
    after(&mut host, 5);
    for movie in intro {
        assert_eq!(after(&mut host, 1).1.as_deref(), Some(*movie));
        host.key(ESCAPE, soon()).expect("the movie hears it");
    }
    assert_eq!(after(&mut host, 1), showing(&["mainmenu"], None));
    let mut visited = BTreeSet::new();
    visit_screens(&mut host, &mut visited);
    assert_eq!(visited.iter().map(String::as_str).collect::<Vec<_>>(), screens);
    let log = ke_log::recent();
    let mut problems = log.iter().filter(|line| line.contains("ERROR"));
    // K2 has no such page, and its screens aren't done.
    assert_eq!(problems.find(|problem| !problem.contains("optgraphicsadv")), None);
}

/// Those of both games. Without a saved game a message comes in the place of their list.
const SCREENS: [&str; 13] = [
    "confirm",
    "mainmenu",
    "optautopause",
    "optfeedback",
    "optgameplay",
    "optgraphics",
    "optionsmain",
    "optkeymapping",
    "optmouse",
    "optresolution",
    "optsound",
    "optsoundadv",
    "titlemovie",
];

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_screen_before_a_game_opens_in_k1() {
    let mut screens = SCREENS.to_vec();
    screens.insert(6, "optgraphicsadv");
    see_everything_before_a_game(Game::K1, &["leclogo", "biologo", "legal"], &screens);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_screen_before_a_game_opens_in_k2() {
    see_everything_before_a_game(Game::K2, &["leclogo", "obsidianent"], &SCREENS);
}
