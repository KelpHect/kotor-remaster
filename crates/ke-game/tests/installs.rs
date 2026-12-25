//! The first ten seconds of a module of each game, with the player's own files.
//!
//! `cargo nextest run -p ke-game --run-ignored only --no-capture` also lists the actions that no handler does yet, those
//! that the shipped scripts call most often first.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use common::resref;
use ke_formats::{Game, Install, ResId, ResType};
use ke_frame::StepInput;
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object, ObjectType};
use ke_game::script::Table;
use ke_game::{Content, Happening, Output, World, module, step};
use ke_script::{Fault, signatures};

fn install(variable: &str) -> Install {
    let root = PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} isn't set")));
    Install::open(root).expect("an install")
}

fn load(install: &Install, name: &str) -> Content {
    let mut resources = install.resources().clone();
    resources.mount_module(resref(name), None).expect("the module");
    let texts = install.talk_table().expect("the texts");
    Content::read(install.game(), Arc::new(texts), &resources).expect("readable files")
}

/// Which scripts started in each step, and on what. Pieces of scripts are left out.
struct Course {
    world: World,
    steps: Vec<Vec<(String, String)>>,
}

/// Starts a campaign in a module and makes steps. Every script must run without a fault, apart from actions that nobody
/// has written yet.
fn play(content: &Content, name: &str, steps: usize) -> Course {
    let mut world = World::new(1);
    module::begin(&mut world, content);
    module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
    module::open(&mut world, content, &Destination::entry(resref(name))).expect("the module opens");
    let mut output = Output::recording();
    let steps = (0..steps).map(|_| {
        step(&mut world, content, &StepInput::default(), &mut output);
        for error in &output.failed {
            assert!(matches!(error.fault, Fault::Refused(_)), "{error}");
        }
        let started = output.happenings().iter().filter_map(|happening| match happening {
            Happening::Script { script, object } => {
                let tag = world.objects.get(*object).map(|object| object.tag().to_string());
                Some((script.to_string(), tag.unwrap_or_default().to_ascii_lowercase()))
            }
            Happening::Piece { .. } | Happening::Action(_) => None,
        });
        started.collect()
    });
    let steps = steps.collect();
    Course { world, steps }
}

impl Course {
    /// How many objects of each type there are.
    fn count(&self, types: &[ObjectType]) -> Vec<usize> {
        types.iter().map(|kind| self.world.objects.of_type(*kind).count()).collect()
    }
}

const TYPES: [ObjectType; 8] = {
    use ObjectType::{Creature, Door, Encounter, Placeable, Sound, Store, Trigger, Waypoint};
    [Creature, Door, Trigger, Encounter, Waypoint, Sound, Placeable, Store]
};

/// The scripts and their order are those of four recordings of the original at the start of a new game. The original
/// spreads them over some twenty frames, because it stops when a frame takes too long.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_endar_spire_comes_to_life_in_the_order_of_the_original() {
    let content = load(&install("KOTOR_INSTALL"), "end_m01aa");
    assert_eq!(content.game(), Game::K1);
    let course = play(&content, "end_m01aa", 600);
    assert_eq!(course.count(&TYPES), [27, 15, 14, 0, 58, 45, 60, 0]);

    let mut runs = course.steps.iter().flatten().map(|(script, tag)| (script.as_str(), tag.as_str()));
    // The area hears of its 26 creatures.
    assert!(runs.by_ref().take(26).all(|run| run == ("k_pend_area01", "untitled")));
    let spawns = runs.filter(|(script, _)| script.contains("spawn") || script.starts_with("k_p"));
    let spawns: Vec<_> = spawns.take_while(|(script, _)| *script != "k_pend_area01").collect();
    let expected = [
        ("k_hen_spawn01", "player"),
        ("k_pdan_trask_9", "end_trask"),
        ("k_def_spawn01", "end_darkjedi01"),
        ("k_pend_room3_02", "sithsoldier"),
        ("k_pend_room3_02", "sithsoldier"),
        ("k_pend_sith_9", "end_sith2"),
        ("k_pend_sith_9", "end_sith3"),
        ("k_pend_sith_9", "end_soldier2"),
        ("k_pend_sith_9", "end_cut2_soldier4"),
        ("k_pend_sith_9", "end_cut2_soldier1"),
        ("k_pend_sith_9", "end_cut2_soldier2"),
        ("k_pend_sith_9", "end_cut2_sith3"),
        ("k_pend_sith_9", "end_cut2_sith2"),
        ("k_pend_sith_9", "end_cut2_sith1"),
        ("k_pend_sith_9", "end_cut2_sith4"),
        ("k_pend_sith_9", "end_cut2_sith5"),
        ("k_pend_sith_9", "end_cut2_soldier3"),
        // Each welder sends itself an event, which ends the round of its level.
        ("k_pend_weld02", "end_weld"),
        ("k_pend_weld01", "end_weld"),
        ("k_pend_weld02", "end_weld"),
        ("k_pend_weld03", "end_weld"),
        ("k_pend_weld02", "end_weld"),
        ("k_pend_weld01", "end_weld"),
        ("k_def_spawn01", "end_gensith"),
        ("k_def_spawn01", "end_gensith"),
        ("k_pend_bridge01", "end_bridgerep1"),
        ("k_pend_bridge01", "end_bridgerep2"),
        ("k_hen_spawn01", "carth"),
    ];
    assert_eq!(spawns, expected);
}

/// Saves in every other second, reads the file back and plays on beside the world that was never saved.
fn save_and_go_on(content: &Content, name: &str) {
    let mut world = play(content, name, 0).world;
    let mut other = world.clone();
    let mut output = Output::default();
    let mut largest = 0;
    for number in 0..600 {
        if number % 120 == 60 {
            let file = other.store();
            largest = largest.max(file.len());
            other = World::restore(&file).expect("the file is whole");
        }
        step(&mut world, content, &StepInput::default(), &mut output);
        step(&mut other, content, &StepInput::default(), &mut output);
        assert_eq!(world.hash(), other.hash(), "step {number}");
    }
    assert_eq!(world, other);
    println!("the largest file of {name} has {largest} bytes");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_endar_spire_goes_on_after_loading() {
    save_and_go_on(&load(&install("KOTOR_INSTALL"), "end_m01aa"), "end_m01aa");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_ebon_hawk_goes_on_after_loading() {
    save_and_go_on(&load(&install("KOTOR2_INSTALL"), "001ebo"), "001ebo");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_ebon_hawk_of_the_second_game_comes_to_life() {
    let content = load(&install("KOTOR2_INSTALL"), "001ebo");
    assert_eq!(content.game(), Game::K2);
    let course = play(&content, "001ebo", 600);
    assert_eq!(course.count(&TYPES), [3, 11, 17, 0, 24, 78, 43, 0]);
    let first = course.steps[0].iter().map(|(script, tag)| (script.as_str(), tag.as_str()));
    // The module hears of every item that a creature has, and twice of those that join others in a container.
    let (items, first): (Vec<_>, Vec<_>) = first.partition(|(script, _)| *script == "k_getitem");
    assert_eq!(items.len(), 24);
    let expected = [
        ("a_bet3m4", "untitled"),
        ("a_bet3m4", "untitled"),
        // Everybody has the first heartbeat right after coming to life.
        ("k_hen_spawn01", "player"),
        ("k_hen_heartbt01", "player"),
        ("k_ai_master", "player"),
        ("k_3cfd_spawn01", "3cfd"),
        ("k_hen_heartbt01", "3cfd"),
        ("k_ai_master", "3cfd"),
        ("k_hen_spawn01", "hk50"),
        ("k_hen_heartbt01", "hk50"),
        ("k_ai_master", "hk50"),
    ];
    assert_eq!(course.world.module.title, "001EBO".into(), "scripts of K2 ask for it");
    assert_eq!(first, expected);
}

/// Prints the actions without a handler and how many shipped scripts call each. There may never be more than `before` that
/// one of them calls.
fn list_missing(install: &Install, before: usize) {
    let mut scripts = BTreeMap::new();
    for resource in install.every_resource().expect("readable archives") {
        if resource.id().kind == ResType::NCS {
            scripts.insert(resource.id().name, resource.read().expect("a readable script"));
        }
    }
    let game = install.game();
    let mut calls = vec![0_u32; signatures(game).len()];
    let total = scripts.len();
    for (name, file) in scripts {
        let mut content = Content::new(game);
        content.add(ResId::new(name, ResType::NCS), file);
        let Some(program) = content.script(name) else { continue };
        let mut called: Vec<u16> = program.actions().collect();
        called.sort_unstable();
        called.dedup();
        for action in called {
            if let Some(count) = calls.get_mut(usize::from(action)) {
                *count += 1;
            }
        }
    }
    let table = Table::of(game);
    let mut missing: Vec<_> =
        table.missing().map(|(number, action)| (calls[usize::from(number)], number, action)).collect();
    missing.sort_by_key(|(count, number, _)| (std::cmp::Reverse(*count), *number));
    let used = missing.iter().filter(|(count, ..)| *count > 0).count();
    println!(
        "{table:?}. Of {} without a handler, {used} are called by one of the {total} shipped scripts:",
        missing.len()
    );
    for (count, number, action) in missing.iter().filter(|(count, ..)| *count > 0) {
        println!("{count:6} scripts  {number:4} {action}");
    }
    assert!(used <= before, "{used} actions that scripts use have no handler, there were {before}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn actions_of_the_first_game_without_a_handler() {
    list_missing(&install("KOTOR_INSTALL"), 300);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn actions_of_the_second_game_without_a_handler() {
    list_missing(&install("KOTOR2_INSTALL"), 345);
}
