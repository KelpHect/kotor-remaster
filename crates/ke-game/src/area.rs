//! The module and its area, and how objects come into the world and leave it.

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use crate::clock::Time;
use crate::event::{Event, Signal, What};
use crate::object::{Object, ObjectType};
use crate::script::{Ctx, Table};
use crate::turn::Level;
use crate::world::World;

/// The module that is played.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Module {
    /// Its name.
    pub name: ResRef,
    /// The name that the player reads. Scripts of K2 tell modules apart by it.
    pub title: Text,
    /// The object that scripts know it by.
    pub object: ObjectId,
    /// Where the player arrives who comes from nowhere in particular.
    pub entry: Vec3,
    /// Which way the player looks then.
    pub entry_direction: Vec3,
    /// Whether the area is still coming to life and the party hasn't arrived.
    pub opening: bool,
}

/// Another module that the party goes to.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Destination {
    /// The module.
    pub module: ResRef,
    /// The tag of the waypoint to arrive at. When there is none, it is the entry of the module.
    pub waypoint: Text,
    /// The movies to show on the way.
    pub movies: Vec<ResRef>,
}

impl Destination {
    /// The entry of a module.
    pub fn entry(module: ResRef) -> Self {
        Self { module, waypoint: Text::default(), movies: Vec::new() }
    }
}

/// The area of the module.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Area {
    /// The name of its files.
    pub name: ResRef,
    /// The object that scripts know it by.
    pub object: ObjectId,
    /// Whether the player's character is in it.
    pub occupied: bool,
    /// Whether the player may not use everything as usual: `SetPlayerRestrictMode`.
    pub restricted: bool,
    /// Where `GetNextObjectInArea` goes on in the list of objects.
    pub cursor: u32,
}

/// Whether an object is new to the area or was there before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// It is new. Creatures make the area run its script for entering.
    New,
    /// It was there when the game was saved or the module was left.
    Restored,
}

/// Puts an object into the area, at the position it has (K1 0x0050dfd0, 0x004fa100).
///
/// The area hears of every new creature, not only of the player's: its script for entering runs once for each.
pub fn enter(world: &mut World, id: ObjectId, arrival: Arrival) {
    let Some(object) = world.objects.get(id) else { return };
    let kind = object.object_type();
    world.objects.place(id);
    if kind != ObjectType::Creature {
        return;
    }
    if world.party.player == id && !world.area.occupied {
        wake(world);
        world.area.occupied = true;
    }
    if arrival == Arrival::New {
        world.events.signal(world.clock.now(), id, world.area.object, Signal::Enter(id));
    }
    match (world.turns.level(id), world.area.occupied) {
        (Some(Level::Idle), true) => world.turns.set(id, Level::Awake),
        (Some(Level::Awake), false) => world.turns.set(id, Level::Idle),
        _ => {}
    }
}

/// The player arrives: everything in the area that can change gets its turns before the rest, from west to east
/// (K1 0x00507220).
fn wake(world: &mut World) {
    for id in world.objects.placed() {
        let Some(object) = world.objects.get(*id) else { continue };
        let wakes = match object.object_type() {
            ObjectType::Creature | ObjectType::AreaOfEffect | ObjectType::Trigger => true,
            ObjectType::Placeable => object.placeable().is_some_and(|placeable| !placeable.fixed),
            // A door without a heartbeat script has nothing to do.
            ObjectType::Door => object.door().is_some_and(|door| !door.fixed) && object.hooks.has_heartbeat(),
            _ => false,
        };
        if wakes && world.turns.level(*id) == Some(Level::Idle) {
            world.turns.set(*id, Level::Awake);
        }
    }
}

/// Takes an object out of the area. It goes on existing (K1 0x0050dc40).
pub fn leave(world: &mut World, id: ObjectId) {
    let Some(object) = world.objects.get(id) else { return };
    let is_creature = object.object_type() == ObjectType::Creature;
    if !world.objects.placed().contains(&id) {
        return;
    }
    world.objects.unplace(id);
    if !is_creature || world.is_dead(id) {
        return;
    }
    if world.party.player == id {
        world.area.occupied = false;
        for other in world.objects.placed() {
            let Some(object) = world.objects.get(*other) else { continue };
            if object.object_type() == ObjectType::Creature && world.turns.level(*other) == Some(Level::Awake) {
                world.turns.set(*other, Level::Idle);
            }
        }
    }
    world.events.signal(world.clock.now(), id, world.area.object, Signal::Exit(id));
}

/// Lets an object disappear after `delay` milliseconds.
pub fn destroy_later(world: &mut World, id: ObjectId, delay: u64) {
    let due: Time = world.clock.now() + delay;
    world.events.post(Event { due, caller: id, target: id, what: What::Destroy });
}

/// Takes an object out of the world for good. The player's character and members of the party stay (K1 0x004fece0).
pub(crate) fn destroy(ctx: &mut Ctx<'_>, id: ObjectId) {
    let world = &mut *ctx.world;
    if world.party.player == id || world.party.contains(id) {
        return;
    }
    leave(world, id);
    world.turns.remove(id);
    world.objects.remove(id);
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetModule, |ctx: &mut Ctx<'_>| ctx.world.module.object);
    table.add(Action::GetModuleFileName, |ctx: &mut Ctx<'_>| Text::from(ctx.world.module.name.as_str()));
    table.add(Action::GetModuleName, |ctx: &mut Ctx<'_>| ctx.world.module.title.clone());
    table.add(Action::StartNewModule, start_new_module);
    table.add(Action::GetArea, get_area);
    table.add(Action::DestroyObject, destroy_object);
    table.add(Action::SetPlayerRestrictMode, |ctx: &mut Ctx<'_>, restricted: bool| {
        ctx.world.area.restricted = restricted;
    });
    // It holds for the party only (K1 0x0053cf70).
    table.add(Action::GetPlayerRestrictMode, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        ctx.world.area.restricted && ctx.world.party.contains(creature)
    });
}

/// The module changes after this step. A second call before that changes where to, and adds its movies (K1 0x00544390).
#[expect(clippy::too_many_arguments, reason = "the action has so many")]
fn start_new_module(
    ctx: &mut Ctx<'_>,
    module: Text,
    waypoint: Text,
    movie1: Text,
    movie2: Text,
    movie3: Text,
    movie4: Text,
    movie5: Text,
    movie6: Text,
) {
    let name = |text: &Text| ResRef::from_bytes(text.as_bytes()).filter(|name| !name.is_empty());
    let Some(module) = name(&module) else { return };
    let mut movies = ctx.world.destination.take().map(|destination| destination.movies).unwrap_or_default();
    movies.extend([movie1, movie2, movie3, movie4, movie5, movie6].iter().filter_map(name));
    ctx.world.destination = Some(Destination { module, waypoint, movies });
}

/// The area that an object is in, or itself when it is the area. The module is in none (K1 0x005366a0).
fn get_area(ctx: &mut Ctx<'_>, target: ObjectId) -> ObjectId {
    match ctx.world.objects.get(target).map(Object::object_type) {
        None | Some(ObjectType::Module) => ObjectId::INVALID,
        Some(_) => ctx.world.area.object,
    }
}

/// K1 0x0052ff20. How the object fades is for the picture only.
fn destroy_object(ctx: &mut Ctx<'_>, object: ObjectId, seconds: f32, _: bool, _: f32, _: Option<i32>) {
    if ctx.world.objects.contains(object) {
        destroy_later(ctx.world, object, u64::from((seconds * 1000.0) as u32));
    }
}
