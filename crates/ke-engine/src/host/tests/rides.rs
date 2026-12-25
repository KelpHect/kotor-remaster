//! Races and fights at turrets, won in the running program with keys and mouse alone.

use ke_frame::MinigameButton;
use ke_game::Global;
use ke_math::Vec2;
use ke_platform::{Event, Key, MouseButton};
use ke_play::route::Route;
use ke_play::{Player, Sight};

use super::*;

const SPACE: Key = Key(0x39);
const A: Key = Key(0x1E);
const D: Key = Key(0x20);

/// Somebody at the keyboard and the mouse. The player of routes decides what to do, and he does it with his hands.
struct Person {
    game: Game,
    player: Player,
    /// Whether the keys for the left and the right are down.
    keys: [bool; 2],
    /// The part of a count that the mouse still has to go.
    rest: Vec2,
}

impl Person {
    fn new(game: Game, route: &str) -> Self {
        let player = Player::new(Route::read(route).expect("a route"));
        Self { game, player, keys: [false; 2], rest: Vec2::ZERO }
    }

    /// Does something in the next step of the program. Nothing any more when the route is over.
    fn act(&mut self, host: &mut Host) -> Option<()> {
        let session = &host.program.session;
        // Without a module it is still loading.
        if let Some(content) = session.files().and_then(Files::content) {
            let input = self.player.act(Sight { world: &session.world, content, output: session.output() })?;
            for event in self.events(&input) {
                host.ask(move |front| front.screens.make_up(event)).expect("the screens are here");
            }
        }
        let (screens, movie) = after(host, 1);
        // Movies, and boxes that explain something.
        if movie.is_some() || screens.last().is_some_and(|screen| screen != "mipc2") {
            host.key(if movie.is_some() { ESCAPE } else { ENTER }, 1, soon()).expect("the program hears it");
        }
        Some(())
    }

    /// The keys of a race are down or not, while the mouse goes as far as he wants. In K2 it steers swoops, too.
    fn events(&mut self, input: &StepInput) -> Vec<Event> {
        let mut events = Vec::new();
        let press = |key| [Event::KeyDown(key), Event::KeyUp(key)];
        let click = [Event::ButtonDown(MouseButton::Left), Event::ButtonUp(MouseButton::Left)];
        let is_race = input.mouse == Vec2::ZERO;
        let mut way = self.rest + input.mouse * Vec2::new(1.0, -1.0);
        if self.game == Game::K2 {
            // Twenty counts in a step are as much as a key.
            way.x += input.steering.x * 20.0;
        } else {
            let wanted = [input.steering.x < -0.4, input.steering.x > 0.4];
            for ((is_down, wanted), key) in self.keys.iter_mut().zip(wanted).zip([A, D]) {
                if *is_down != wanted {
                    events.push(if wanted { Event::KeyDown(key) } else { Event::KeyUp(key) });
                    *is_down = wanted;
                }
            }
        }
        let counts = way.to_array().map(f32::round);
        self.rest = way - Vec2::from_array(counts);
        events.push(Event::MouseMoved(counts.map(|counts| counts as i32)));
        for command in &input.commands {
            match command {
                Command::Minigame(MinigameButton::Fire) if self.game == Game::K1 && is_race => {
                    events.extend(press(SPACE))
                }
                Command::Minigame(MinigameButton::Fire) => events.extend(click),
                Command::Minigame(MinigameButton::Jump) => events.extend(press(SPACE)),
                _ => {}
            }
        }
        events
    }
}

const ENTER: u8 = 28;

/// Begins in a module, where the numbers of the story are these, lets its script start a race or a fight there, and plays that
/// to its end. Gives back the program in the module after it.
fn play(game: Game, module: &str, story: &[(&str, i32)], scripts: &[&str], route: &str) -> Host {
    play_with([0; 3], game, module, story, scripts, route)
}

/// The same with these parts in the swoop, which are rows of `swoopupgrade.2da`.
fn play_with(swoop: [i32; 3], game: Game, module: &str, story: &[(&str, i32)], scripts: &[&str], route: &str) -> Host {
    let folder = Folder::new(&format!("ride {} {swoop:?}", scripts.join(" ")));
    let mut host = start(&folder, vec![installed(game)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    host.enter(name(module), String::new(), soon()).expect("the module is there");
    after(&mut host, 60);
    host.program.session.world.minigame.swoop = swoop;
    let object = host.program.session.world.party.leader();
    let scripts = scripts.iter().map(|script| Command::RunScript { script: name(script), object });
    let story = story.iter().map(|(name, value)| Command::SetGlobalNumber { name: (*name).to_owned(), value: *value });
    let input = StepInput { commands: story.chain(scripts).collect(), ..StepInput::default() };
    host.program.session.step(&input).expect("the module is in memory");
    let mut person = Person::new(game, route);
    while person.act(&mut host).is_some() {}
    person.player.lines().iter().for_each(|line| println!("{line}"));
    assert!(person.player.has_passed(), "{:?}", person.player.lines());
    host
}

fn name(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

fn number(host: &Host, variable: &str) -> i32 {
    match host.program.session.world.globals.get(variable) {
        Some(Global::Number(number)) => i32::from(*number),
        other => panic!("{variable} is {other:?}"),
    }
}

/// The first race on Taris, against a time of 38.43 seconds.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_race_of_k1_is_won_with_two_keys_and_the_space_bar() {
    let scripts = ["k_ptar_racefirst", "k_ptar_swooprun"];
    let host = play(Game::K1, "tar_m03af", &[], &scripts, "module tar_m03mg\nrace timeout=120\nmodule tar_m03af");
    let [won, seconds] = ["Tar_SwoopStatus", "TAR_SWOOP_SEC"].map(|variable| number(&host, variable));
    println!("{seconds} seconds");
    assert_eq!(won, 2, "the script after the race says so");
}

/// A race on Telos, with a swoop as it comes. The script after it notes a better time than the one before, and the second of
/// the four rivals needs 44.73 seconds.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_race_of_k2_is_won_with_the_mouse_and_the_space_bar() {
    let route = "module 211tel\nrace timeout=120\nmodule 207tel\nidle 1";
    let host = play(Game::K2, "207tel", &[], &["a_207race"], route);
    let [minutes, seconds, rest] = ["MIN", "SEC", "MSEC"].map(|part| number(&host, &format!("211TEL_SWOOP_B_{part}")));
    println!("{minutes}:{seconds}.{rest}");
    assert!((1..4473).contains(&(minutes * 6000 + seconds * 100 + rest)));
}

/// The fastest rival needs 41.27 seconds.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_best_swoop_of_k2_wins_against_everybody() {
    let route = "module 211tel\nrace timeout=120\nmodule 207tel\nidle 1";
    let host = play_with([4, 8, 12], Game::K2, "207tel", &[], &["a_207race"], route);
    println!("{} seconds", number(&host, "211TEL_SWOOP_B_SEC"));
    assert_eq!(number(&host, "207TEL_Swoop_Champ"), 1, "the script after the race says so");
}

/// Nothing in the game runs this script.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_workshop_for_the_swoop_opens_and_closes() {
    let mut host = play(Game::K2, "207tel", &[], &["k_ptar_swoopup"], "idle 0");
    assert_eq!(after(&mut host, 2).0, ["mipc2", "swoopup"]);
    assert!(host.program.session.world.clock.is_paused());
    let then = host.press("BTN_BACK".into(), None, soon()).expect("the button is there");
    assert_eq!((then.open, host.program.session.world.clock.is_paused()), (vec!["mipc2".to_owned()], false));
}

/// The fight on the way from Taris.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_turret_of_k1_is_held_with_the_mouse() {
    let story = [("K_KOTOR_MASTER", 10), ("K_STAR_MAP", 0)];
    let host =
        play(Game::K1, "stunt_07", &story, &["k_ren_taris03"], "module m12ab\nturret timeout=180\nmodule ebo_m12aa");
    assert_eq!(number(&host, "ebo_num_fighters"), 0);
}

/// The fight over Iziz.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_turret_of_k2_is_held_with_the_mouse() {
    play(Game::K2, "504ond", &[], &["a_505turret"], "module 505ond\nturret timeout=180\nmodule 504ond");
}
