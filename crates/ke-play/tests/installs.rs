//! A look at every module of both games, with the player's own files.

use std::env;

use ke_play::{Files, visit_all};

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
