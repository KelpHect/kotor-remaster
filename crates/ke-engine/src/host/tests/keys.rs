//! Keys that the player has given to other actions, from the page for that to what the leader then does.

use ke_frame::MinigameView;
use ke_math::Vec3;

use super::*;

const W: u8 = 0x11;
const F: u8 = 0x21;
const G: u8 = 0x22;
const S: u8 = 0x1F;
const A: u8 = 0x1E;
const SPACE: u8 = 0x39;
const ENTER: u8 = 0x1C;
const CAPS_LOCK: u8 = 0x3A;

/// The program with the main menu of an installed game.
fn begin(folder: &Folder, game: Game) -> Host {
    let mut host = start(folder, vec![installed(game)], |wanted| wanted.skips_intro = true);
    after(&mut host, 6);
    host
}

fn press(host: &mut Host, button: &str) {
    host.press(button.into(), None, soon()).unwrap_or_else(|error| panic!("{button}: {error}"));
}

fn key(host: &mut Host, key: u8, steps: u32) {
    host.key(key, steps, soon()).expect("the program hears it");
}

/// Gives actions other keys on the page for that: the page, the row of it, and the key.
fn give_keys(host: &mut Host, changes: &[(&str, u32, u8)]) {
    ["BTN_OPTIONS", "BTN_GAMEPLAY", "BTN_KEYMAP"].into_iter().for_each(|button| press(host, button));
    for (page, row, new) in changes {
        press(host, page);
        host.press("LST_EventList".into(), Some(*row), soon()).expect("the list has the row");
        key(host, *new, 1);
    }
    press(host, "BTN_Accept");
    for _ in 0..2 {
        key(host, ESCAPE, 1);
    }
    assert_eq!(after(host, 2), showing(&["mainmenu"], None));
}

fn enter(host: &mut Host, module: &str) {
    host.enter(ResRef::new(module).expect("short"), String::new(), soon()).expect("the module is there");
    click_through(host);
}

fn place(host: &Host) -> Vec3 {
    let world = &host.program.session.world;
    world.objects.get(world.party.leader()).expect("the leader is there").position()
}

/// How far the leader goes while a key is down for a second.
fn way(host: &mut Host, held: u8) -> f32 {
    after(host, 60);
    let before = place(host);
    key(host, held, 60);
    place(host).distance(before)
}

fn close_boxes(host: &mut Host) {
    while !matches!(after(host, 2).0.last().map(String::as_str), None | Some("mipc2" | "pause")) {
        key(host, ENTER, 1);
    }
}

fn is_paused(host: &Host) -> bool {
    host.program.session.world.clock.is_paused()
}

/// In both games the first action is to walk forwards, and it takes the key of walking backwards.
fn walk_and_pause_with_other_keys(game: Game, module: &str) {
    let folder = Folder::new(&format!("keys {game}"));
    let mut host = begin(&folder, game);
    give_keys(&mut host, &[("BTN_Filter_Move", 0, S)]);
    enter(&mut host, module);
    let (new, old) = (way(&mut host, S), way(&mut host, W));
    assert!(new > 0.5 && old < 0.1, "{new} and {old} metres");
    key(&mut host, SPACE, 1);
    assert!(is_paused(&host));
    // The first time a box explains it.
    close_boxes(&mut host);
    key(&mut host, SPACE, 1);
    assert!(!is_paused(&host));

    // Another run of the program.
    drop(host);
    let mut host = begin(&folder, game);
    enter(&mut host, module);
    let (new, old) = (way(&mut host, S), way(&mut host, W));
    assert!(new > 0.5 && old < 0.1, "{new} and {old} metres after a restart");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn other_keys_steer_the_leader_of_k1() {
    walk_and_pause_with_other_keys(Game::K1, "end_m01aa");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn other_keys_steer_the_leader_of_k2() {
    walk_and_pause_with_other_keys(Game::K2, "101per");
}

/// Goes to the race on Taris, past the movies and the boxes, until the swoop gains speed.
pub fn begin_race(host: &mut Host, shift: impl Fn(&mut Host)) {
    host.enter(ResRef::new("tar_m03af").expect("short"), String::new(), soon()).expect("the module is there");
    let object = host.program.session.world.party.leader();
    let run = |script| Command::RunScript { script: ResRef::new(script).expect("short"), object };
    let input = StepInput { commands: vec![run("k_ptar_racefirst"), run("k_ptar_swooprun")], ..StepInput::default() };
    host.program.session.step(&input).expect("the module is in memory");
    let deadline = soon();
    while race(host).is_none_or(|race| race.speed <= 0.0) {
        assert!(!deadline.is_over(), "the race doesn't begin: {:?}", race(host));
        let (screens, movie) = after(host, 5);
        if movie.is_some() || screens.last().is_some_and(|screen| screen != "mipc2") {
            key(host, if movie.is_some() { ESCAPE } else { ENTER }, 1);
        }
        shift(host);
    }
}

pub fn race(host: &Host) -> Option<MinigameView> {
    let session = &host.program.session;
    view(&session.world, session.files().and_then(Files::content)?, session.output()).minigame
}

/// The keys to the left and to shoot, which shifts the gears, are others: the third and the fifth action of the page for
/// minigames.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn other_keys_steer_a_race() {
    let folder = Folder::new("keys race");
    let mut host = begin(&folder, Game::K1);
    give_keys(&mut host, &[("BTN_Filter_Mini", 2, F), ("BTN_Filter_Mini", 4, G)]);
    begin_race(&mut host, |host| key(host, G, 1));
    let mut aside = |held| {
        let before = race(&host).expect("a race").offset;
        key(&mut host, held, 20);
        race(&host).expect("a race").offset.x - before.x
    };
    let (old, new) = (aside(A), aside(F));
    assert!(old == 0.0 && new < -0.5, "{old} and {new} metres to the side");
}

/// K1 0x00621210.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_key_lets_the_player_look_with_the_eyes_of_the_leader() {
    let folder = Folder::new("keys look");
    let mut host = begin(&folder, Game::K1);
    enter(&mut host, "end_m01aa");
    let look = |host: &Host| host.program.session.world.control.is_free_look();
    key(&mut host, CAPS_LOCK, 1);
    after(&mut host, 2);
    assert!(look(&host));
    assert!(way(&mut host, W) < 0.01, "it stays where it is");
    let facing = |host: &Host| {
        let world = &host.program.session.world;
        world.objects.get(world.party.leader()).expect("the leader is there").orientation
    };
    let before = facing(&host);
    key(&mut host, A, 30);
    assert!(facing(&host).distance(before) > 0.3, "it turns");
    key(&mut host, CAPS_LOCK, 1);
    after(&mut host, 2);
    assert!(!look(&host));
    assert!(way(&mut host, W) > 0.5);
}
