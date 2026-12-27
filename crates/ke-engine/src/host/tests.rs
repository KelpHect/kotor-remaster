//! The program from its start on, without a window.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::{env, fs};

use ke_formats::gff::Gender;
use ke_formats::{Game, Install, ResRef};
use ke_frame::{Activity, Command, PlayerAction, StepInput};
use ke_game::area::Destination;
use ke_game::party::summary::{News, note};
use ke_game::save::{Export, Header};
use ke_game::{Content, Global, view};
use ke_jobs::Background;
use ke_play::Files;
use ke_reflect::json::Json;

use super::*;
use crate::made_up::Folder;
use crate::program::Wanted;

mod keys;
mod pad;
mod rides;
mod settings;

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
    host.key(ESCAPE, 1, soon()).expect("the movie hears it");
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

/// The module in which the party is.
fn module(host: &Host) -> &str {
    host.program.session.world.module.name.as_str()
}

/// Leaves for a module as soon as the game goes on.
fn leave_for(host: &mut Host, to: &str, movies: &[&str]) {
    let name = |name: &str| ResRef::new(name).expect("short");
    let movies = movies.iter().map(|movie| name(movie)).collect();
    host.program.session.world.destination = Some(Destination { movies, ..Destination::entry(name(to)) });
}

#[test]
fn the_menu_of_k2_remembers_the_last_game() {
    let folder = Folder::new("title");
    let install = folder.with_game(Game::K2);
    let open = || start(&folder, vec![install.clone()], |wanted| wanted.skips_intro = true);
    let mut host = open();
    after(&mut host, 6);
    assert_eq!((host.program.view().known_music, host.program.view().title.lord), (0, 0));
    host.enter(ResRef::new("301nar").expect("short"), String::new(), soon()).expect("the module is there");
    host.program.session.world.globals.declare("GBL_MAIN_SITH_LORD", Global::Number(2));
    host.program.ask(ProgramCommand::ToMainMenu);
    after(&mut host, 60);
    let title = |host: &Host| (host.program.view().known_music, host.program.view().title.lord);
    assert_eq!(title(&host), (1 << 3, 2));
    drop(host);
    let mut host = open();
    after(&mut host, 6);
    assert_eq!(title(&host), (1 << 3, 2), "in the next run, too");
}

#[test]
fn a_new_game_begins_in_the_first_module_and_goes_on_in_others() {
    let folder = Folder::new("new");
    let install = folder.with_game(Game::K1);
    fs::write(install.join("modules").join("damaged.rim"), "no module").expect("the folder is there");
    let mut host = start(&folder, vec![install], |wanted| wanted.skips_intro = true);
    assert_eq!(after(&mut host, 6), showing(&["mainmenu"], None));
    host.press("BTN_NEWGAME".into(), None, soon()).expect("the menu has the button");
    after(&mut host, 60);
    assert_eq!(host.program.view().activity, Activity::Creating);
    assert!(host.program.session.world.creation.is_some(), "the game waits for a character");
    host.program.ask(ProgramCommand::ToMainMenu);
    assert_eq!(after(&mut host, 60), showing(&["mainmenu"], None));
    assert_eq!(host.program.session.world.creation, None);

    // The made-up game has nothing to make a character from.
    host.enter(ResRef::new("end_m01aa").expect("short"), String::new(), soon()).expect("the module is there");
    // Nor has it a layout for what is on the display while it runs.
    assert_eq!(after(&mut host, 60), showing(&[], None));
    assert_eq!(module(&host), "end_m01aa");
    let steps = host.program.session.world.clock.step();
    after(&mut host, 100);
    assert_eq!(host.program.session.world.clock.step(), steps + 100, "it runs");

    leave_for(&mut host, "end_m01ab", &["legal"]);
    assert_eq!(after(&mut host, 5).1.as_deref(), Some("legal"));
    let steps = host.program.session.world.clock.step();
    assert_eq!(after(&mut host, 60), showing(&[], None));
    assert_eq!(module(&host), "end_m01ab");
    assert!(host.program.session.world.clock.step() < steps + 60, "the game waits for the movie");

    // Some scripts name modules that the game doesn't have. Everybody stays then.
    leave_for(&mut host, "nowhere", &[]);
    let steps = host.program.session.world.clock.step();
    assert_eq!(after(&mut host, 10), showing(&[], None));
    assert_eq!((module(&host), &host.program.session.world.destination), ("end_m01ab", &None));
    assert_eq!(host.program.session.world.clock.step(), steps + 10, "it runs");

    // Nobody can go on in a module that can't be read.
    leave_for(&mut host, "damaged", &[]);
    assert_eq!(after(&mut host, 10), showing(&["mainmenu"], None));
    assert_eq!(module(&host), "");
}

#[test]
fn tools_reach_the_water_of_the_open_area() {
    let folder = Folder::new("water");
    let install = folder.with_game(Game::K1);
    let mut host = start(&folder, vec![install], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    let water = |host: &mut Host| {
        let answer = Host::tools().call(host, "water", &Json::parse("{}").expect("valid JSON"), soon());
        answer.expect_err("there is none").message
    };
    assert_eq!(water(&mut host), "no area is open");
    host.enter(ResRef::new("end_m01ab").expect("short"), String::new(), soon()).expect("the module is there");
    assert!(water(&mut host).contains("end_m01ab"), "the made-up area has no layout");
}

#[test]
fn a_saved_game_goes_on_where_it_was() {
    let folder = Folder::new("saves");
    let install = folder.with_game(Game::K1);
    let begin = |folder: &Folder| {
        let mut host = start(folder, vec![install.clone()], |wanted| wanted.skips_intro = true);
        after(&mut host, 6);
        host
    };
    let list = |saves: SavedGames| saves.games.into_iter().map(|save| (save.folder, save.name)).collect::<Vec<_>>();
    let name = |name: &str| ResRef::new(name).expect("short");
    let mut host = begin(&folder);
    assert_eq!(list(host.saved_games(soon()).expect("a list")), []);
    host.enter(name("end_m01ab"), String::new(), soon()).expect("the module is there");
    assert_eq!(module(&host), "end_m01ab");
    let saved = [("000002 - Game1".to_owned(), "Before the door".to_owned())];
    assert_eq!(list(host.save_game("Before the door".into(), None, soon()).expect("it is saved")), saved);
    after(&mut host, 200);
    let steps = host.program.session.world.clock.step();
    // The game saves itself on its way to another module.
    host.enter(name("end_m01aa"), String::new(), soon()).expect("the module is there");
    host.program.ask(ProgramCommand::QuickSave);
    let all = [("000000 - QUICKSAVE".to_owned(), String::new()), ("000001 - AUTOSAVE".to_owned(), String::new())];
    assert_eq!(list(host.saved_games(soon()).expect("a list")), [&all[..], &saved].concat());

    // Another run of the program.
    drop(host);
    let mut host = begin(&folder);
    host.load_game("000002 - Game1".into(), soon()).expect("it goes on");
    assert_eq!(module(&host), "end_m01ab");
    assert!(host.program.session.world.clock.step() < steps, "what came later never happened");
    host.load_game("000001 - AUTOSAVE".into(), soon()).expect("it goes on");
    assert_eq!(module(&host), "end_m01aa");
    host.program.ask(ProgramCommand::DeleteSave { folder: "000002 - Game1".into() });
    assert_eq!(list(host.saved_games(soon()).expect("a list")), all);
    let now = module(&host).to_owned();
    host.load_game("000002 - Game1".into(), soon()).expect("the program goes on");
    assert_eq!(module(&host), now, "a save that is gone changes nothing");
}

#[test]
fn a_save_of_the_original_goes_on_too_and_stays_as_it_is() {
    let folder = Folder::new("original");
    let install = folder.with_game(Game::K1);
    let mut host = start(&folder, vec![install.clone()], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    let name = |name: &str| ResRef::new(name).expect("short");
    host.enter(name("end_m01ab"), String::new(), soon()).expect("the module is there");

    // The original would write this game so.
    let install = Install::open(install).expect("the game");
    let mut resources = install.resources().clone();
    resources.mount_module(name("end_m01ab"), None).expect("the module is there");
    let texts = install.talk_table().expect("the texts");
    let content = Content::read(Game::K1, Arc::new(texts), &resources).expect("readable files");
    let world = &host.program.session.world;
    let header = Header::of(world, &content, "Before the door");
    let (source, picture, date) = (None, &[][..], [126, 1]);
    let export = Export { world, content: &content, install: &install, source, header: &header, picture, date };
    let files = export.files().expect("the files of a save");
    let folders = Folders::new(Some(&folder.0.join("data"))).expect("the folder is named");
    let place = folders.saves(Game::K1).join("000005 - Game4");
    fs::create_dir_all(&place).expect("the folder is writable");
    files.iter().for_each(|(name, bytes)| fs::write(place.join(name), bytes).expect("the folder is writable"));

    host.enter(name("end_m01aa"), String::new(), soon()).expect("the module is there");
    host.load_game("000005 - Game4".into(), soon()).expect("it goes on");
    assert_eq!(module(&host), "end_m01ab");
    assert!(host.program.session.world.campaign.is_loaded);
    let steps = host.program.session.world.clock.step();
    after(&mut host, 60);
    assert_eq!(host.program.session.world.clock.step(), steps + 60, "it runs");
    host.save_game("After the door".into(), Some("000005 - Game4".into()), soon()).expect("it is saved");
    for (name, bytes) in &files {
        assert!(fs::read(place.join(name)).is_ok_and(|now| now == *bytes), "{name} has changed");
    }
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
    assert!(fs::read(file).expect("the picture is there").starts_with(b"\x89PNG"));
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
            host.key(ESCAPE, 1, soon()).expect("the screen hears it");
        }
        // A button may lead back.
        if after(host, 0).0.len() < now.open.len() {
            return;
        }
    }
}

/// From the start of the program through every screen in front of a game.
fn see_everything_before_a_game(game: Game, intro: &[&str], screens: usize) {
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: None, console: false }).expect("no file");
    let folder = Folder::new(&format!("front {game}"));
    let mut host = start(&folder, vec![installed(game)], |_| ());
    after(&mut host, 5);
    for movie in intro {
        assert_eq!(after(&mut host, 1).1.as_deref(), Some(*movie));
        host.key(ESCAPE, 1, soon()).expect("the movie hears it");
    }
    assert_eq!(after(&mut host, 1), showing(&["mainmenu"], None));
    let mut visited = BTreeSet::new();
    visit_screens(&mut host, &mut visited);
    assert!(visited.len() >= screens, "{visited:?}");
    let log = ke_log::recent();
    assert_eq!(log.iter().find(|line| line.contains("ERROR")), None);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_screen_before_a_game_opens_in_k1() {
    see_everything_before_a_game(Game::K1, &["leclogo", "biologo", "legal"], 14);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_screen_before_a_game_opens_in_k2() {
    see_everything_before_a_game(Game::K2, &["leclogo", "obsidianent"], 13);
}

/// How much memory this process has to itself, in megabytes.
fn memory() -> u64 {
    let id = std::process::id();
    let ask = format!("(Get-Process -Id {id}).PrivateMemorySize64");
    let answer = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output();
    let answer = answer.expect("every Windows has it").stdout;
    String::from_utf8_lossy(&answer).trim().parse::<u64>().expect("a number") >> 20
}

/// Makes a character, for whom the game chooses the most.
fn make_a_character(host: &mut Host) {
    let steps = [
        ("mainmenu", "BTN_NEWGAME"),
        ("classsel", "BTN_SEL3"),
        ("maincg", "QUICK_CHAR_BTN"),
        ("maincg", "BTN_STEPNAME1"),
        ("portcust", "BTN_ACCEPT"),
        ("maincg", "BTN_STEPNAME2"),
        ("name", "END_BTN"),
        ("maincg", "BTN_STEPNAME3"),
    ];
    for (screen, button) in steps {
        assert_eq!(after(host, 60).0.last().map(String::as_str), Some(screen));
        host.press(button.into(), None, soon()).unwrap_or_else(|error| panic!("{screen}: {error}"));
    }
}

/// Chooses the first answer and skips every line, until nobody has talked for a second. Some begin a little later.
fn click_through(host: &mut Host) {
    const ENTER: u8 = 28;
    let open = |host: &mut Host| after(host, 5);
    let mut quiet = 0;
    for _ in 0..600 {
        let (screens, movie) = open(host);
        if movie.is_none() && screens == ["mipc2"] {
            quiet += 1;
            if quiet == 12 {
                return;
            }
            continue;
        }
        quiet = 0;
        host.key(if movie.is_some() { ESCAPE } else { ENTER }, 1, soon()).expect("the game hears it");
    }
    panic!("somebody still talks: {:?}", open(host));
}

/// A new game of an installed game: the player walks, looks around, and goes on in another module. A game that runs for three
/// minutes needs no more memory than one that runs for half a minute.
fn play_from_the_main_menu(game: Game, first: &str, second: &str) {
    const W: u8 = 17;
    let folder = Folder::new(&format!("play {game}"));
    let mut host = start(&folder, vec![installed(game)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    make_a_character(&mut host);
    after(&mut host, 120);
    assert_eq!(module(&host), first);
    if game == Game::K1 {
        // K2 begins with somebody else.
        let world = &host.program.session.world;
        let hero = world.objects.get(world.party.player).expect("the character is there");
        let content = host.program.session.files().and_then(Files::content).expect("the module");
        let name = hero.full_name(content, Gender::Male).to_string();
        assert_eq!((name.split(' ').count(), hero.creature().map(|hero| hero.sheet.level())), (2, Some(1)), "{name}");
    }
    let place = |host: &Host| {
        let world = &host.program.session.world;
        world.objects.get(world.party.leader()).expect("the leader is there").position()
    };
    click_through(&mut host);
    let before = place(&host);
    host.key(W, 60, soon()).expect("the game hears it");
    let way = place(&host).distance(before);
    assert!((0.5..8.0).contains(&way), "{way} metres in a second");

    after(&mut host, 2_000);
    let early = memory();
    after(&mut host, 8_000);
    let late = memory();
    assert!(late < early + 20, "{early} MB became {late} MB");

    let before = place(&host);
    host.save_game("Here".into(), None, soon()).expect("it is saved");
    leave_for(&mut host, second, &[]);
    after(&mut host, 120);
    assert_eq!(module(&host), second);
    click_through(&mut host);
    // What the player hears here is nothing new in the game that was saved before.
    const NEWS: &str = "statussummary";
    note(&mut host.program.session.world, News::ItemLost);
    assert_eq!(after(&mut host, 60), showing(&["mipc2", NEWS], None));
    host.load_game("000002 - Game1".into(), soon()).expect("it goes on");
    assert_eq!(module(&host), first);
    let way = place(&host).distance(before);
    assert!(way < 0.1, "the leader is {way} metres from where it was");
    let open = after(&mut host, 60).0;
    assert!(!open.iter().any(|screen| screen == NEWS), "{open:?}");

    // The party falls. The game goes slower and slower, and at last there is the main menu.
    host.program.session.world.combat.is_lost = true;
    let steps = host.program.session.world.clock.step();
    after(&mut host, 300);
    let steps = host.program.session.world.clock.step() - steps;
    assert!((60..200).contains(&steps), "{steps} steps in 5 seconds");
    after(&mut host, 1200);
    assert_eq!(after(&mut host, 1), showing(&["mainmenu"], None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_new_game_of_k1_can_be_played() {
    play_from_the_main_menu(Game::K1, "end_m01aa", "end_m01ab");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_new_game_of_k2_can_be_played() {
    play_from_the_main_menu(Game::K2, "001ebo", "101per");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn another_game_is_loaded_from_the_menu_of_a_running_one() {
    let folder = Folder::new("menu");
    let mut host = start(&folder, vec![installed(Game::K1)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    make_a_character(&mut host);
    after(&mut host, 120);
    host.save_game("Here".into(), None, soon()).expect("it is saved");
    click_through(&mut host);
    for button in ["BTN_OPT", "BTN_LOADGAME", "BTN_SAVELOAD", "BTN_OK"] {
        host.press(button.into(), None, soon()).unwrap_or_else(|error| panic!("{error}"));
    }
    // The first save of the list is the one that the game made on its way into the first module, where a movie comes first.
    assert_eq!(after(&mut host, 120), showing(&["mipc2"], Some("01a")));
}

/// The places in which the world stands still for a screen. Scripts of the game open them: a shop in a conversation, the
/// workbench and the galaxy map on the ship, and Pazaak in a cantina. The leader opens a locker by itself.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_visits_places_and_acts_there() {
    const ENTER: u8 = 28;
    let folder = Folder::new("places");
    let mut host = start(&folder, vec![installed(Game::K1)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    let name = |name: &str| ResRef::new(name).expect("short");
    let order = |host: &mut Host, command: Command| {
        let input = StepInput { commands: vec![command], ..StepInput::default() };
        host.program.session.step(&input).expect("the module is in memory");
    };
    // Goes on until a screen is open, past everything that somebody says or the game explains.
    let wait_for = |host: &mut Host, screen: &str| {
        for _ in 0..200 {
            let open = after(host, 10).0;
            match open.last().map(String::as_str) {
                Some(top) if top == screen => return open,
                Some("mipc2") => {}
                _ => drop(host.key(ENTER, 1, soon()).expect("the game hears it")),
            }
        }
        panic!("{screen} didn't open: {:?}", after(host, 1));
    };
    let visit = |host: &mut Host, module: &str, script: &str, screens: &[&str]| {
        host.enter(name(module), String::new(), soon()).expect("the module is there");
        let object = host.program.session.world.party.leader();
        order(host, Command::RunScript { script: name(script), object });
        assert_eq!(wait_for(host, screens[screens.len() - 1]), [&["mipc2"], screens].concat(), "{script}");
    };
    let press =
        |host: &mut Host, button: &str| host.press(button.into(), None, soon()).expect("the button is there").open;
    let goods = |host: &Host| {
        let session = &host.program.session;
        let content = session.files().and_then(|files| files.content()).expect("a module is open");
        let game = view(&session.world, content, session.output());
        (game.menu.credits, game.menu.items.len())
    };

    visit(&mut host, "danm13", "k_pdan_droids", &["store"]);
    host.program.session.world.supplies.purse.credits = 1000;
    after(&mut host, 2);
    let before = goods(&host);
    // The first of the goods costs little, so nobody asks whether the player really wants it.
    assert_eq!(press(&mut host, "BTN_Accept"), ["mipc2", "store"]);
    let after_deal = goods(&host);
    assert!(after_deal.0 < before.0 && after_deal.1 == before.1 + 1, "{before:?} {after_deal:?}");
    assert_eq!(press(&mut host, "BTN_Cancel"), ["mipc2"]);

    for (script, screen) in [("k_pebo_upgrade", "upgradesel"), ("k_pebn_galaxy", "galaxymap")] {
        visit(&mut host, "ebo_m41aa", script, &[screen]);
        assert_eq!(press(&mut host, "BTN_BACK"), ["mipc2"]);
    }

    visit(&mut host, "tar_m02ae", "k_ptar_pazup", &["pazaaksetup", "pazaakwager"]);
    assert_eq!(press(&mut host, "BTN_WAGER"), ["mipc2", "pazaaksetup"]);
    for card in 0..10 {
        press(&mut host, &format!("BTN_AVAIL0{}", card / 2));
    }
    assert_eq!(press(&mut host, "BTN_ATEXT"), ["mipc2", "pazaaksetup", "confirm"]);
    assert_eq!(press(&mut host, "BTN_OK"), ["mipc2", "pazaaksetup", "pazaakgame"]);
    after(&mut host, 60);
    press(&mut host, "BTN_XTEXT");
    let now = host.screens(300, soon()).expect("the opponent plays");
    let total = now.controls.iter().find(|control| control.tag == "LBL_NPCTOTAL").expect("it has points");
    assert_ne!(total.name, "0");
    let asked = host.key(ESCAPE, 1, soon()).expect("the screen hears it").open;
    assert_eq!(asked.last().map(String::as_str), Some("confirm"));
    assert!(!press(&mut host, "BTN_OK").iter().any(|screen| screen.starts_with("pazaak")));

    host.enter(name("end_m01aa"), String::new(), soon()).expect("the module is there");
    click_through(&mut host);
    let target = host.program.session.world.objects.by_tag(b"end_locker01")[0];
    for _ in 0..20 {
        order(&mut host, Command::Act { action: PlayerAction::Use, target });
        if after(&mut host, 200).0.last().is_some_and(|top| top == "container") {
            break;
        }
        // Somebody has begun to talk, and the leader has forgotten where it was going.
        click_through(&mut host);
    }
    assert_eq!(after(&mut host, 0).0, ["mipc2", "container"]);
    let before = goods(&host);
    press(&mut host, "BTN_OK");
    assert!(goods(&host).1 > before.1, "what was in it is in the bag");
}
