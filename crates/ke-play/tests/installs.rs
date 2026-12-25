//! A look at every module of both games, with the player's own files.

use std::env;
use std::path::Path;

use ke_formats::ResRef;
use ke_game::{Global, Output, World};
use ke_play::route::Route;
use ke_play::{Files, Library, Player, Sight, Start, make_step, visit_all};

/// Every module opens and goes on for some seconds, and the same campaign goes the same way three times.
fn every_module_goes_on(variable: &str) {
    let files = Files::open(env::var(variable).expect("the variable names the folder of the game")).expect("a game");
    let modules = files.install().modules().expect("the folder can be listed");
    let visits = visit_all(&files, &modules, 5);
    assert_eq!(visits.iter().map(|visit| visit.module).collect::<Vec<_>>(), modules, "each once and in order");
    let failed: Vec<_> = visits.iter().filter_map(|visit| Some((visit.module, visit.error.as_ref()?))).collect();
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_module_of_the_first_game_goes_on() {
    every_module_goes_on("KOTOR_INSTALL");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_module_of_the_second_game_goes_on() {
    every_module_goes_on("KOTOR2_INSTALL");
}

/// Plays a route that begins with a new campaign in a module.
fn play(variable: &str, module: &str, route: &str) -> (Player, World) {
    let mut files =
        Files::open(env::var(variable).expect("the variable names the folder of the game")).expect("a game");
    let start = Start::Campaign(ResRef::new(module).expect("short"));
    let mut world = start.world(&mut files, Path::new("no saves"), 1).expect("the module opens");
    let (mut player, mut output) = (Player::new(Route::read(route).expect("a route")), Output::default());
    loop {
        let content = files.module(world.module.name).expect("the module is there");
        let Some(input) = player.act(Sight { world: &world, content, output: &output }) else { return (player, world) };
        make_step(&mut world, &mut files, &input, &mut output).expect("the module is there");
    }
}

/// Rides a race from the script that starts it to the module after it. Gives back how many hundredths of a second it took, by
/// what the scripts of the race have noted.
fn race(variable: &str, [from, script, race, back]: [&str; 4], time: &str) -> i32 {
    let route = format!("script {script}\nmodule {race}\nrace timeout=120\nmodule {back}");
    let (player, world) = play(variable, from, &route);
    assert!(player.has_passed(), "{:?}", player.lines());
    let part = |part: &str| match world.globals.get(&format!("{time}_{part}")) {
        Some(Global::Number(number)) => i32::from(*number),
        other => panic!("{time}_{part} is {other:?}"),
    };
    let hundredths = part("MIN") * 6000 + part("SEC") * 100 + part("MSEC");
    println!("{race}: {hundredths} hundredths of a second");
    hundredths
}

/// The time to beat on Taris is 38.43 seconds at first (script k_ptar_racefirst).
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_races_of_the_first_game_can_be_won() {
    let races = [
        (["tar_m03af", "k_ptar_swooprun", "tar_m03mg", "tar_m03af"], "TAR_SWOOP", 3843),
        (["tat_m17ae", "k_ptat_swoop04", "tat_m17mg", "tat_m17ae"], "TAT_SWOOP", 3000),
        (["manm26ab", "k_pman_swoop42", "manm26mg", "manm26ab"], "MAN_SWOOP", 3000),
    ];
    for (modules, time, limit) in races {
        assert!(race("KOTOR_INSTALL", modules, time) < limit, "{modules:?}");
    }
}

/// The limits are the times of the second of four rivals (scripts k_207tel_enter, k_503_enter); the first ones are two seconds
/// faster, which takes a better swoop. On Nar Shaddaa a race only has to be over in time.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_races_of_the_second_game_can_be_won() {
    let races = [
        (["207tel", "a_207race", "211tel", "207tel"], "211TEL_SWOOP", 4473),
        (["301nar", "a_371race", "371nar", "301nar"], "371NAR_SWOOP", 10_000),
        (["503ond", "a_510race", "510ond", "503ond"], "510OND_SWOOP", 4711),
    ];
    for (modules, time, second) in races {
        assert!(race("KOTOR2_INSTALL", modules, time) < second, "{modules:?}");
    }
}
