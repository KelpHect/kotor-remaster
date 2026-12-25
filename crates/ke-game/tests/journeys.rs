//! Going from module to module of the games, with the player's own files.

mod common;

use std::collections::BTreeMap;

use common::{begin, install, load, resref};
use ke_formats::{Install, ResRef};
use ke_frame::{ObjectId, StepInput};
use ke_game::area::Destination;
use ke_game::object::{Object, ObjectType};
use ke_game::trigger::jump;
use ke_game::{Content, Output, World, module, step};
use ke_math::Vec3;

/// Makes steps until the player has arrived in the module.
fn arrive(world: &mut World, content: &Content, output: &mut Output) {
    for _ in 0..200 {
        step(world, content, &StepInput::default(), output);
        if world.objects.placed().contains(&world.party.player) {
            return;
        }
    }
    panic!("nobody arrives");
}

/// The ways out of the area: the object, a place on its ground, the module and the waypoint there.
fn ways(world: &World) -> Vec<(ObjectId, Vec3, ResRef, String)> {
    let ways = world.area.regions.iter().filter_map(|region| {
        let passage = world.objects.get(region.object)?.passage().filter(|passage| !passage.module.is_empty())?;
        let corners = region.outline.len() as f32;
        let middle = region.outline.iter().fold(Vec3::ZERO, |sum, corner| sum + *corner) / corners;
        Some((region.object, middle, passage.module, passage.target.to_string()))
    });
    ways.collect()
}

/// Lets the leader stand in a way out until the party leaves, and gives back where it goes.
fn leave(world: &mut World, content: &Content, output: &mut Output, place: Vec3) -> Destination {
    let leader = world.party.leader();
    jump(world, leader, place);
    for _ in 0..60 {
        step(world, content, &StepInput::default(), output);
        if let Some(destination) = &world.destination {
            return destination.clone();
        }
    }
    panic!("the party doesn't leave through {place:?}");
}

/// What the C++ engine's test `kotor_taris_transition` was about, and the way back.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn the_party_goes_to_another_module_and_comes_back() {
    for (variable, name) in
        [("KOTOR_INSTALL", "tar_m03aa"), ("KOTOR_INSTALL", "danm14aa"), ("KOTOR2_INSTALL", "103per")]
    {
        let install = install(variable);
        let here = load(&install, name);
        let (mut world, mut output) = (begin(&here, name), Output::default());
        arrive(&mut world, &here, &mut output);
        let creatures = |world: &World| -> Vec<ObjectId> {
            let all = world.objects.of_type(ObjectType::Creature).map(Object::id);
            all.filter(|id| !world.party.contains(*id)).collect()
        };
        let before = creatures(&world);
        // Nobody leaves through the way that he stands in already.
        let here_already = |way: ObjectId| {
            let leader = world.objects.get(world.party.leader()).expect("the leader").position();
            world.area.region(way).is_some_and(|region| region.contains(leader))
        };
        let other = ways(&world).into_iter().find(|(way, ..)| !here_already(*way));
        let (_, place, module, waypoint) = other.expect("a way out");
        let destination = leave(&mut world, &here, &mut output, place);
        assert_eq!((destination.module, destination.waypoint.to_string()), (module, waypoint.clone()));

        let there = load(&install, module.as_str());
        module::open(&mut world, &there, &destination).expect("the module opens");
        let other = world.objects.by_tag(waypoint.to_ascii_lowercase().as_bytes()).iter();
        let arrival = other.filter_map(|id| world.objects.get(*id)).find(|object| object.waypoint().is_some());
        let arrival = arrival.expect("the waypoint").position();
        arrive(&mut world, &there, &mut output);
        assert_eq!(world.objects.get(world.party.player).map(Object::position), Some(arrival), "{name} to {module}");
        assert!(before.iter().all(|id| world.objects.get(*id).is_none_or(|object| object.creature().is_none())));

        // Everybody is still there who was. Some scripts bring others.
        module::open(&mut world, &here, &Destination::entry(resref(name))).expect("the module opens again");
        arrive(&mut world, &here, &mut output);
        let after = creatures(&world);
        assert!(before.iter().all(|id| after.contains(id)), "{name}: {after:?} after {before:?}");
    }
}

/// Every way out of every module: it names a module that exists and a waypoint in it.
fn look_at_ways(install: &Install) -> Vec<String> {
    let names = install.modules().expect("the modules");
    let (mut ways_out, mut waypoints) = (Vec::new(), BTreeMap::new());
    for name in &names {
        let content = load(install, name.as_str());
        let world = begin(&content, name.as_str());
        let tags =
            world.objects.of_type(ObjectType::Waypoint).map(|object| object.tag().to_string()).collect::<Vec<_>>();
        waypoints.insert(*name, tags);
        ways_out.extend(
            ways(&world).into_iter().map(|(_, _, module, target)| (*name, module, target.to_ascii_lowercase())),
        );
    }
    println!("{} ways between {} modules", ways_out.len(), names.len());
    let leads_nowhere = |(_, module, target): &&(ResRef, ResRef, String)| {
        !waypoints.get(module).is_some_and(|tags| tags.contains(target))
    };
    let nowhere = ways_out.iter().filter(leads_nowhere);
    nowhere.map(|(from, module, target)| format!("{from} to {module}, {target}")).collect()
}

#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn every_way_out_has_another_end() {
    // These are mistakes of the games: a module without a waypoint for it, or a waypoint of another name.
    assert_eq!(look_at_ways(&install("KOTOR_INSTALL")), ["tar_m09aa to tar_m09ab, "]);
    let in_k2 = look_at_ways(&install("KOTOR2_INSTALL"));
    assert_eq!(
        in_k2,
        [
            "232tel to 298tel, from_232tel",
            "301nar to 302nar, from_302",
            "410dxn to 411dxn, from_410dxn",
            "511ond to 504ond, from_510ond"
        ]
    );
}
