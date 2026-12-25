//! The module and its area, and how objects come into the world and leave it.

use ke_formats::ResRef;
use ke_frame::{AreaAmbience, AreaMusic, ObjectId};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use crate::ai::Reward;
use crate::ambience::{Daytime, Sky};
use crate::animation::{self, Scenery};
use crate::cinema::{self, Fade};
use crate::clock::Time;
use crate::event::{Event, Signal, What};
use crate::item;
use crate::map::Explored;
use crate::module::Stage;
use crate::object::{Object, ObjectType, remains};
use crate::party::stealth;
use crate::script::{Ctx, Table};
use crate::trigger::Region;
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
    /// The hour in which the night ends.
    pub dawn: u8,
    /// The hour in which it begins.
    pub dusk: u8,
    /// The time of day when it last looked at the clock.
    pub daytime: Daytime,
    /// How far the visit of the party is.
    pub stage: Stage,
    /// What it has heard of items.
    pub news: item::News,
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
    /// Whether the player can't go back to the ship or change the party on the map.
    pub unescapable: bool,
    /// K2: whether the player can't go home over the map: `SetDisableTransit`.
    pub is_transit_off: bool,
    /// The ground that notices who is on it, in the order in which it came.
    pub regions: Vec<Region>,
    /// The number of the crossing to another module that has begun, while the picture turns dark.
    pub crossing: Option<u8>,
    /// The number of the last one.
    pub(crate) last_crossing: u8,
    /// Where `GetNextObjectInArea` goes on in the list of objects.
    pub cursor: u32,
    /// What its rooms do.
    pub scenery: Scenery,
    /// Its music, as scripts have left it.
    pub music: AreaMusic,
    /// Its background sound.
    pub background: AreaAmbience,
    /// Its fog and weather.
    pub sky: Sky,
    /// What the party has seen of it.
    pub explored: Explored,
    /// What the party gets for staying unseen in it.
    pub reward: Reward,
}

/// How an object comes into the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// With the module, out of an encounter, or as the player's character. Creatures make the area run its script for
    /// entering.
    New,
    /// It was there when the module was left, or a script created it, or it is a companion. The area doesn't hear of it
    /// (K1 0x0052f820, 0x00565130).
    Quiet,
}

/// Puts an object into the area, at the position it has (K1 0x0050dfd0, 0x004fa100).
///
/// The area hears of every new creature, not only of the player's: its script for entering runs once for each. Triggers
/// around the place don't notice it before it moves; [`jump`](crate::trigger::jump) there tells them at once.
pub fn enter(world: &mut World, id: ObjectId, arrival: Arrival) {
    let Some(object) = world.objects.get_mut(id) else { return };
    animation::begin_anew(object);
    let kind = object.object_type();
    world.objects.place(id);
    if kind != ObjectType::Creature {
        return;
    }
    if world.party.leader() == id && !world.area.occupied {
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
            // The original leaves static placeables out, but none is: see their template.
            ObjectType::Creature | ObjectType::AreaOfEffect | ObjectType::Trigger | ObjectType::Placeable => true,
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
    world.area.regions.retain(|region| region.object != id);
    if !is_creature || world.is_dead(id) {
        return;
    }
    if world.party.leader() == id {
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

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetModule, |ctx: &mut Ctx<'_>| ctx.world.module.object);
    table.add(Action::GetModuleFileName, |ctx: &mut Ctx<'_>| Text::from(ctx.world.module.name.as_str()));
    table.add(Action::GetModuleName, |ctx: &mut Ctx<'_>| ctx.world.module.title.clone());
    table.add(Action::StartNewModule, start_new_module);
    // No script of the games calls it. The picture while a module loads goes by the module (K1 0x00560cd0, 0x005f3480).
    table.add(Action::SetAreaTransitionBMP, |_: &mut Ctx<'_>, _: i32, _: Text| {});
    table.add(Action::GetArea, get_area);
    table.add(Action::DestroyObject, remains::destroy_object);
    // Nobody can hide any more then (K1 0x00506b90).
    table.add(Action::SetPlayerRestrictMode, |ctx: &mut Ctx<'_>, restricted: bool| {
        if restricted && !ctx.world.area.restricted {
            stealth::end_all(ctx.world);
        }
        ctx.world.area.restricted = restricted;
    });
    table.add(Action::SetAreaUnescapable, |ctx: &mut Ctx<'_>, unescapable: bool| {
        ctx.world.area.unescapable = unescapable;
    });
    // What it holds and wears goes with it (K2 0x00698190).
    table.k2(Action::EnableRendering, |ctx: &mut Ctx<'_>, id: ObjectId, shown: bool| {
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.hidden = !shown;
        }
    });
    table.add(Action::GetAreaUnescapable, |ctx: &mut Ctx<'_>| ctx.world.area.unescapable);
    table.add(Action::GetTransitionTarget, get_transition_target);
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
    if ctx.world.dialogue.is_active() {
        cinema::fade(ctx.world, Fade::to(Vec3::ZERO, 0.0, 0.0));
    }
}

/// The object that a door or a trigger leads to, if it is in this module (K1 0x0053e3c0).
fn get_transition_target(ctx: &mut Ctx<'_>, place: ObjectId) -> ObjectId {
    let objects = &ctx.world.objects;
    let Some(object) = objects.get(place) else { return ObjectId::INVALID };
    let Some(passage) = object.passage() else { return ObjectId::INVALID };
    // Only triggers mind what the tag names. For doors the first object that has it will do (K1 0x00589580).
    let is_to_waypoint = passage.is_to_waypoint && object.trigger().is_some();
    let is_waypoint = |id: ObjectId| objects.get(id).map(Object::object_type) == Some(ObjectType::Waypoint);
    let targets = objects.by_tag(passage.target.as_bytes());
    targets.iter().copied().find(|id| !is_to_waypoint || is_waypoint(*id)).unwrap_or_default()
}

/// The area that an object is in, or itself when it is the area. The module is in none (K1 0x005366a0).
fn get_area(ctx: &mut Ctx<'_>, target: ObjectId) -> ObjectId {
    match ctx.world.objects.get(target).map(Object::object_type) {
        None | Some(ObjectType::Module) => ObjectId::INVALID,
        Some(_) => ctx.world.area.object,
    }
}
