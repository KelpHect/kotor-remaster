//! What the player can tell by looking: the checks of a route, and lists for whoever writes one.

use std::fmt::Write as _;

use ke_formats::ResRef;
use ke_game::object::{Object, ObjectType};
use ke_game::{Global, World, item};
use ke_math::Vec3;

use super::Sight;
use super::fight::Fallen;
use crate::route::{Creatures, Expectation};
use crate::troubles::Troubles;

/// Whether something is true, with what was found.
pub(super) fn check(
    what: &Expectation,
    sight: Sight<'_>,
    troubles: &Troubles,
    fallen: &Fallen,
) -> Result<String, String> {
    let world = sight.world;
    match what {
        Expectation::Module(name) => {
            let is = world.module.name;
            verdict(is == *name, format!("the module is {is}"))
        }
        Expectation::Dialogue(name) => {
            let is = world.dialogue.talk().map(|talk| talk.file());
            let is_it = is.is_some_and(|is| is.as_str().eq_ignore_ascii_case(name));
            verdict(is_it, is.map_or_else(|| "nobody talks".to_owned(), |is| format!("the conversation is {is}")))
        }
        Expectation::Global(name, wanted) => {
            let value = global(world, name).ok_or_else(|| format!("no variable is called {name}"))?;
            verdict(wanted.holds(value), format!("it is {value}"))
        }
        Expectation::LocalBoolean(tag, index, wanted) => {
            let object = first(world, tag)?;
            let is = object.locals.switch(*index) != 0;
            verdict(is == *wanted, format!("it is {is}"))
        }
        Expectation::ScriptFailures(wanted) => {
            let count = troubles.count();
            verdict(wanted.holds(count as f32), format!("{count} failures"))
        }
        Expectation::Alive(which) => {
            let (found, dead) = count(sight, which, fallen);
            verdict(
                found > dead && which.count.is_none_or(|count| count == found),
                format!("{dead} of {found} are dead"),
            )
        }
        Expectation::Dead(which) => {
            let (found, dead) = count(sight, which, fallen);
            verdict(
                found > 0 && found == dead && which.count.is_none_or(|count| count == found),
                format!("{dead} of {found} are dead"),
            )
        }
        Expectation::Kind(tag, kind) => {
            let kinds: Vec<&str> = objects(world, tag).map(|object| kind_name(object.object_type())).collect();
            verdict(!kinds.is_empty() && kinds.iter().all(|other| other == kind), format!("found {kinds:?}"))
        }
        Expectation::Near(tag, limit) => {
            let distance = distance(world, first(world, tag)?);
            verdict(distance <= *limit, format!("it is {distance:.1} m away"))
        }
        Expectation::Journal(tag, wanted) => {
            let state = world.journal.state(tag.as_bytes());
            verdict(wanted.holds(state as f32), format!("the quest is at {state}"))
        }
        Expectation::Item(template, wanted) => {
            let name = ResRef::new(template).ok_or_else(|| format!("{template} is no name of a file"))?;
            // What nobody wears belongs to all of them, so it is counted with the first one only.
            let leader = item::count_of(world, sight.leader(), name);
            let others = world.party.members().iter().skip(1).filter_map(|id| world.objects.get(*id)?.creature());
            let worn = others.flat_map(|member| member.goods.worn.iter());
            let worn = worn.filter(|(_, id)| world.objects.get(*id).is_some_and(|item| item.template == name)).count();
            let count = leader as f32 + worn as f32;
            verdict(wanted.holds(count), format!("the party has {count}"))
        }
        Expectation::Party(tag) => {
            let is_in = world.party.members().iter().filter_map(|id| world.objects.get(*id)).any(|o| has_tag(o, tag));
            verdict(is_in, if is_in { String::new() } else { "it isn't in the party".to_owned() })
        }
        _ => Err("this engine can't tell yet".to_owned()),
    }
}

fn verdict(is_true: bool, detail: String) -> Result<String, String> {
    if is_true { Ok(detail) } else { Err(detail) }
}

/// The value of a variable of the campaign as a number.
fn global(world: &World, name: &str) -> Option<f32> {
    match world.globals.get(name)? {
        Global::Boolean(value) => Some(u8::from(*value).into()),
        Global::Number(value) => Some((*value).into()),
        Global::String(_) | Global::Location(_) => None,
    }
}

fn has_tag(object: &Object, tag: &str) -> bool {
    object.tag().as_bytes().eq_ignore_ascii_case(tag.as_bytes())
}

/// The objects of the area with a tag.
fn objects<'a>(world: &'a World, tag: &str) -> impl Iterator<Item = &'a Object> {
    world.objects.by_tag(tag.as_bytes()).iter().filter_map(|id| world.objects.get(*id))
}

fn first<'a>(world: &'a World, tag: &str) -> Result<&'a Object, String> {
    objects(world, tag).next().ok_or_else(|| format!("nothing has the tag {tag}"))
}

/// How far an object is from the member of the party that the player controls, on the ground.
fn distance(world: &World, object: &Object) -> f32 {
    let Some(leader) = world.objects.get(world.party.leader()) else { return f32::INFINITY };
    let way = object.position() - leader.position();
    (way.x * way.x + way.y * way.y).sqrt()
}

/// How many creatures there are, and how many of them are dead. Those count, too, whose bodies have vanished.
fn count(sight: Sight<'_>, which: &Creatures, fallen: &Fallen) -> (usize, usize) {
    let world = sight.world;
    let is_near = |place: Vec3| which.range.is_none_or(|range| (place - sight.place()).truncate().length() <= range);
    let creatures = objects(world, &which.tag).filter(|object| object.object_type() == ObjectType::Creature);
    let creatures: Vec<&Object> = creatures.filter(|object| is_near(object.position())).collect();
    let dead = creatures.iter().filter(|object| world.is_dead(object.id())).count();
    let gone = fallen.gone(sight, &which.tag).filter(|place| is_near(*place)).count();
    (creatures.len() + gone, dead + gone)
}

/// The names of types in routes.
fn kind_name(kind: ObjectType) -> &'static str {
    match kind {
        ObjectType::Module => "module",
        ObjectType::Area => "area",
        ObjectType::Creature => "creature",
        ObjectType::Item => "item",
        ObjectType::Trigger => "trigger",
        ObjectType::Door => "door",
        ObjectType::AreaOfEffect => "areaofeffect",
        ObjectType::Waypoint => "waypoint",
        ObjectType::Placeable => "placeable",
        ObjectType::Store => "store",
        ObjectType::Encounter => "encounter",
        ObjectType::Sound => "sound",
    }
}

/// What stands around, for whoever writes a route: numbers, tags and places, one object after the other from near to far.
pub(super) fn list(sight: Sight<'_>, kinds: &[String], range: Option<f32>) -> String {
    let world = sight.world;
    let mut found: Vec<(f32, &Object)> = world
        .objects
        .placed()
        .iter()
        .filter_map(|id| world.objects.get(*id))
        .filter(|object| kinds.is_empty() || kinds.iter().any(|kind| kind == kind_name(object.object_type())))
        .map(|object| (distance(world, object), object))
        .filter(|(distance, _)| range.is_none_or(|range| *distance <= range))
        .collect();
    found.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let mut text = String::new();
    for (distance, object) in found {
        let at = object.position();
        let (id, kind, tag) = (object.id().raw(), kind_name(object.object_type()), object.tag());
        // Writing to a string can't fail.
        let _ = write!(text, "{id:x} {kind} {tag} at {:.2},{:.2},{:.2}, {distance:.1} m; ", at.x, at.y, at.z);
    }
    text
}

/// What the character is, has and can, for whoever writes a route.
pub(super) fn sheet(sight: Sight<'_>) -> String {
    let world = sight.world;
    let Some(leader) = world.objects.get(sight.leader()) else { return String::new() };
    let Some(creature) = leader.creature() else { return String::new() };
    let items = item::belongings(world, leader.id()).filter_map(|id| world.objects.get(id));
    let items = items.map(|item| format!("{} x{}", item.template, item.item().map_or(0, |item| item.count)));
    let items = items.collect::<Vec<_>>().join(", ");
    let (level, points, credits) = (creature.sheet.level(), leader.all_hit_points(), world.supplies.purse.credits);
    let force = creature.all_force_points();
    format!(
        "level {level}, {points}/{} hit points, {force} Force points, {credits} credits: {items}",
        leader.max_hit_points
    )
}

/// The variables of the campaign that say something.
pub(super) fn globals(world: &World, words: &[String]) -> String {
    let wanted = |name: &str| words.is_empty() || words.iter().any(|word| name.contains(&word.to_ascii_lowercase()));
    let said = world.globals.iter().filter(|(name, _)| wanted(name)).filter_map(|(name, _)| {
        let value = global(world, name).filter(|value| *value != 0.0)?;
        Some(format!("{name}={value}"))
    });
    said.collect::<Vec<_>>().join(" ")
}
