//! The whole way from the main menu into a game with nothing but a controller.

use ke_math::{Vec2, Vec3};

use super::*;

/// Holds buttons for a tenth of a second at most, and lets go.
fn tap(host: &mut Host, buttons: &str) -> Vec<String> {
    hold(host, buttons, [0.0; 4], 2);
    after(host, 4).0
}

/// Holds buttons and both sticks for some steps.
fn hold(host: &mut Host, buttons: &str, [right, up, look_right, look_up]: [f32; 4], steps: u32) {
    let done = host.controller(buttons.into(), Vec2::new(right, up), Vec2::new(look_right, look_up), steps, soon());
    done.unwrap_or_else(|error| panic!("{buttons}: {error}"));
}

fn unplug(host: &mut Host) {
    host.ask(|front| front.screens.make_up_pad(None)).expect("the screens are here");
}

fn place(host: &Host) -> Vec3 {
    let world = &host.program.session.world;
    world.objects.get(world.party.leader()).expect("the leader is there").position()
}

fn shaking(host: &mut Host) -> [f32; 2] {
    host.ask(|front| front.screens.seen().shaking).expect("the screens are here")
}

/// Goes past movies, conversations and boxes until nothing has come for a second.
fn listen(host: &mut Host) {
    let mut quiet = 0;
    for _ in 0..800 {
        let (screens, movie) = after(host, 5);
        quiet = if movie.is_none() && screens[0] == "mipc2" && screens[1..].iter().all(|top| top == "pause") {
            quiet + 1
        } else {
            0
        };
        if quiet == 12 {
            return;
        }
        if quiet == 0 {
            tap(host, "A");
        }
    }
    panic!("somebody still talks: {:?}", after(host, 0));
}

fn begin(folder: &Folder, game: Game, module: &str) -> Host {
    let mut host = start(folder, vec![installed(game)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    // To the options and back.
    let mut screens = vec!["mainmenu".to_owned()];
    for _ in 0..12 {
        screens = tap(&mut host, "RT");
        let is_there = host.ask(|front| front.screens.describe()).expect("the screens are here");
        if is_there.iter().any(|node| node.is_active && node.tag == "BTN_OPTIONS") {
            screens = tap(&mut host, "A");
            break;
        }
    }
    assert_eq!(screens.last().map(String::as_str), Some("optionsmain"));
    assert_eq!(tap(&mut host, "B").last().map(String::as_str), Some("mainmenu"));
    host.enter(ResRef::new(module).expect("short"), String::new(), soon()).expect("the module is there");
    listen(&mut host);
    host
}

fn walk_and_open_everything(game: Game, module: &str) -> Host {
    let folder = Folder::new(&format!("pad {game}"));
    let mut host = begin(&folder, game, module);
    let before = place(&host);
    hold(&mut host, "", [0.0, 1.0, 0.0, 0.0], 60);
    let (forward, whole) = (place(&host) - before, place(&host).distance(before));
    assert!(whole > 0.5, "{whole} metres");
    let before = place(&host);
    hold(&mut host, "", [0.0, 0.4, 0.0, 0.0], 60);
    let part = place(&host).distance(before);
    assert!(part > 0.1 && part < whole, "{part} metres with the stick half way, {whole} with all of it");
    // The camera turns, so that ahead is somewhere else.
    hold(&mut host, "", [0.0, 0.0, 1.0, 0.0], 60);
    let before = place(&host);
    hold(&mut host, "", [0.0, 1.0, 0.0, 0.0], 60);
    let other = place(&host) - before;
    let turn = forward.normalize_or_zero().dot(other.normalize_or_zero());
    assert!(turn < 0.9, "{forward:?} and then {other:?}");

    // X pauses the game, which explains that once, and lets it go on.
    let is_paused = |host: &Host| host.program.session.world.clock.is_paused();
    for should_pause in [true, false] {
        listen(&mut host);
        if is_paused(&host) != should_pause {
            tap(&mut host, "X");
        }
        while after(&mut host, 2).0.last().is_some_and(|top| top == "confirm") {
            tap(&mut host, "A");
        }
        assert_eq!(is_paused(&host), should_pause);
    }

    // The pages of the menu, one after the other with the shoulders.
    let mut seen = BTreeSet::new();
    let mut screens = tap(&mut host, "Start");
    for _ in 0..12 {
        let top = screens.last().cloned().unwrap_or_default();
        if top.starts_with("confirm") {
            // The game explains the menu.
            screens = tap(&mut host, "A");
            continue;
        }
        seen.insert(top);
        screens = tap(&mut host, "RB");
    }
    assert!(seen.len() >= 7, "{seen:?}");
    for _ in 0..6 {
        if after(&mut host, 4).0 != ["mipc2"] {
            tap(&mut host, "B");
        }
    }
    assert_eq!(after(&mut host, 4).0, ["mipc2"]);
    assert_eq!(tap(&mut host, "Back").last().map(String::as_str), Some("map"));
    tap(&mut host, "B");

    // Without the controller nothing moves, and with it everything goes on.
    unplug(&mut host);
    after(&mut host, 60);
    let before = place(&host);
    after(&mut host, 30);
    assert!(place(&host).distance(before) < 0.05);
    hold(&mut host, "", [0.0, 1.0, 0.0, 0.0], 60);
    assert!(place(&host).distance(before) > 0.3);
    host
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_controller_is_enough_for_k1() {
    let mut host = walk_and_open_everything(Game::K1, "end_m01aa");
    // A script shakes it, but not in the hands of somebody who uses the keys.
    let object = host.program.session.world.module.object;
    let script = ResRef::new("k_pend_explosion").expect("short");
    let input = StepInput { commands: vec![Command::RunScript { script, object }], ..StepInput::default() };
    // Nothing but the stick tells here that somebody uses it.
    hold(&mut host, "", [0.0, 1.0, 0.0, 0.0], 5);
    host.program.session.step(&input).expect("the module is in memory");
    let mut strongest = [0.0_f32; 2];
    for _ in 0..120 {
        after(&mut host, 1);
        let [left, right] = shaking(&mut host);
        strongest = [strongest[0].max(left), strongest[1].max(right)];
    }
    assert!(strongest.iter().any(|strength| *strength > 0.1), "{strongest:?}");
    host.key(0x2A, 1, soon()).expect("the program hears it");
    assert_eq!(shaking(&mut host), [0.0; 2]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_controller_is_enough_for_k2() {
    walk_and_open_everything(Game::K2, "101per");
}

/// The shoulders choose somebody, A does what is usual, and the cross what is in the slots.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_controller_chooses_a_target_and_acts_on_it() {
    let folder = Folder::new("pad target");
    let mut host = begin(&folder, Game::K1, "end_m01aa");
    let target = |host: &Host| {
        let session = &host.program.session;
        let content = session.files().and_then(Files::content).expect("a module is open");
        view(&session.world, content, session.output()).playing.target.map(|target| target.object)
    };
    let mut seen = BTreeSet::new();
    for _ in 0..6 {
        tap(&mut host, "RB");
        seen.extend(target(&host).map(|object| format!("{object:?}")));
    }
    assert!(!seen.is_empty(), "nobody is there");
    let before = place(&host);
    tap(&mut host, "A");
    let mut has_acted = false;
    for _ in 0..40 {
        let screens = after(&mut host, 10).0;
        has_acted |= screens != ["mipc2"] || place(&host).distance(before) > 0.2;
    }
    assert!(has_acted, "the leader goes there or does it");
}

/// A shifts the gears, and the stick steers.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_controller_steers_a_race() {
    let folder = Folder::new("pad race");
    let mut host = start(&folder, vec![installed(Game::K1)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    keys::begin_race(&mut host, |host| hold(host, "A", [0.0; 4], 1));
    let before = keys::race(&host).expect("a race").offset.x;
    hold(&mut host, "", [-1.0, 0.0, 0.0, 0.0], 60);
    let aside = keys::race(&host).expect("a race").offset.x - before;
    assert!(aside < -0.5, "{aside} metres to the side");
}
