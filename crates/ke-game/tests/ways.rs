//! Ways and walks in areas of the games, with the player's own files.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use common::resref;
use ke_formats::{Install, Pth};
use ke_frame::{ObjectId, StepInput};
use ke_game::area::Destination;
use ke_game::movement::{self, Gait, Walk};
use ke_game::object::{Creature, Kind, Object, ObjectType};
use ke_game::task::Task;
use ke_game::{Content, Output, World, module, step};
use ke_math::{Vec2, Vec3};

fn load(variable: &str, name: &str) -> Content {
    let root = PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} isn't set")));
    let install = Install::open(root).expect("an install");
    let mut resources = install.resources().clone();
    resources.mount_module(resref(name), None).expect("the module");
    let texts = install.talk_table().expect("the texts");
    Content::read(install.game(), Arc::new(texts), &resources).expect("readable files")
}

/// The module with nobody in it but the player, and without the objects of these types.
fn empty(content: &Content, name: &str, without: &[ObjectType]) -> (World, ObjectId) {
    let mut world = World::new(1);
    module::begin(&mut world, content);
    module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
    module::open(&mut world, content, &Destination::entry(resref(name))).expect("the module opens");
    let player = world.party.player;
    let others = without.iter().flat_map(|kind| world.objects.of_type(*kind));
    let others: Vec<ObjectId> = others.map(Object::id).filter(|id| *id != player).collect();
    for id in others {
        ke_game::area::leave(&mut world, id);
        world.turns.remove(id);
        world.objects.remove(id);
    }
    world.events.clear();
    // The module puts the player at its entry first.
    let mut output = Output::default();
    (0..60).for_each(|_| step(&mut world, content, &StepInput::default(), &mut output));
    (world, player)
}

/// For every path point the number of the part of the area that it belongs to: one can walk between points of the same
/// part.
fn parts(points: &Pth) -> Vec<usize> {
    let mut parts = vec![usize::MAX; points.points.len()];
    for first in 0..parts.len() {
        let mut open = vec![first];
        while let Some(point) = open.pop() {
            if parts[point] == usize::MAX {
                parts[point] = first;
                open.extend(&points.points[point].leads_to);
            }
        }
    }
    parts
}

/// Ways between the path points of an area, and how long the walk along the longest one takes.
fn check(variable: &str, name: &str, without: &[ObjectType]) {
    let content = load(variable, name);
    let (mut world, player) = empty(&content, name, without);
    let paths = content.paths().expect("path points");
    let points: Vec<Vec3> = paths.points.iter().map(|point| point.position.extend(0.0)).collect();
    let parts = parts(paths);
    let (mut found, mut apart, mut lost, mut longest) = (0, 0, Vec::new(), (0.0, Vec::new(), Vec3::ZERO));
    let begin = Instant::now();
    // Not all pairs: some hundreds of them say enough.
    let pairs = (0..points.len()).flat_map(|from| (from + 1..points.len()).map(move |to| (from, to)));
    let pairs: Vec<(usize, usize)> = pairs.step_by((points.len() * points.len() / 800).max(1)).collect();
    for (from, to) in &pairs {
        match movement::way(&world, &content, player, points[*from], points[*to]) {
            Ok(way) => {
                found += 1;
                let mut length = points[*from].truncate().distance(way[0].truncate());
                length += way.windows(2).map(|leg| leg[0].truncate().distance(leg[1].truncate())).sum::<f32>();
                if length > longest.0 {
                    longest = (length, way, points[*from]);
                }
            }
            Err(obstacle) if parts[*from] == parts[*to] => lost.push((points[*from], points[*to], obstacle)),
            Err(_) => apart += 1,
        }
    }
    let each = begin.elapsed() / pairs.len() as u32;
    println!(
        "{name}: {found} of {} ways, {apart} between parts that no path joins, {each:?} each, the longest {:.1} m",
        pairs.len(),
        longest.0
    );
    for (from, to, obstacle) in lost.iter().take(10) {
        println!("  none from {from:?} to {to:?}: {obstacle:?}");
    }
    let (length, way, from) = longest;
    let goal = way[way.len() - 1];
    world.objects.set_position(player, from);
    let object = world.objects.get_mut(player).expect("the player");
    object.tasks.clear();
    object.tasks.push(Task::Walk(Walk::to(goal).at(Gait::Run)));
    let mut output = Output::default();
    let (mut steps, mut slowest, mut walked, mut last) = (0, std::time::Duration::ZERO, 0.0, from);
    let begin = Instant::now();
    while !world.objects.get(player).expect("the player").tasks.is_empty() && steps < 60 * 600 {
        let start = Instant::now();
        step(&mut world, &content, &StepInput::default(), &mut output);
        slowest = slowest.max(start.elapsed());
        steps += 1;
        let place = world.objects.get(player).expect("the player").position();
        walked += place.truncate().distance(last.truncate());
        last = place;
    }
    let mean = begin.elapsed() / steps;
    let seconds = steps as f32 / 60.0;
    println!(
        "  walked {walked:.1} m of {length:.1} m in {:.1} s, {:.2} m from the goal; a step takes {mean:?}, at most {slowest:?}",
        seconds,
        last.distance(goal)
    );
    assert_eq!(lost.len(), 0, "every path point can be reached from every other");
    assert!(last.distance(goal) < 0.01, "it stopped at {last:?}, not at {goal:?}");
    assert!((walked - length).abs() < 1.0, "it walked {walked} m of {length} m");
    // The player of both games runs 5.4 metres a second, along the ground: slopes are longer than on a map. Speeding up and
    // slowing down take a little time, too.
    let least = length / 5.4;
    assert!((least..least * 1.03 + 1.0).contains(&seconds), "it took {seconds} s, not {least} s");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_every_path_point_can_be_reached() {
    // Encounters bring in creatures, who would stand in the way, and scripts of triggers take the walk away for the story.
    let without = [ObjectType::Creature, ObjectType::Door, ObjectType::Encounter, ObjectType::Trigger];
    ["end_m01aa", "tar_m03aa"].iter().for_each(|name| check("KOTOR_INSTALL", name, &without));
}

/// Some passages are sealed by placeables until the story opens them. Nobody looks for a way through those.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_every_path_point_can_be_reached() {
    let without = [ObjectType::Creature, ObjectType::Door, ObjectType::Placeable, ObjectType::Trigger];
    ["101per", "202tel", "301nar", "401dxn"].iter().for_each(|name| check("KOTOR2_INSTALL", name, &without));
}

/// Walls beside the door from the elevator are in line with the seam between two rooms.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_leader_gets_into_the_south_of_the_upper_city() {
    let content = load("KOTOR_INSTALL", "tar_m02ab");
    let (mut world, player) =
        empty(&content, "tar_m02ab", &[ObjectType::Creature, ObjectType::Door, ObjectType::Trigger]);
    world.objects.set_position(player, Vec3::new(220.874, 130.549, 0.0));
    let south = StepInput { movement: Vec2::Y, heading: -std::f32::consts::FRAC_PI_2, ..StepInput::default() };
    (0..60).for_each(|_| step(&mut world, &content, &south, &mut Output::default()));
    let place = world.objects.get(player).expect("the player").position();
    assert!(place.y < 126.0, "he stands at {place:?}");
}
