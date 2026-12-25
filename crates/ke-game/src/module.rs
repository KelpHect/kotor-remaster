//! Opening a module: every object of its area is made, then the player arrives.

use std::error::Error;
use std::fmt;

use ke_formats::area::{Are, Git, Placed};
use ke_formats::gff::Gender;
use ke_formats::ifo::{Ifo, ModuleScripts};
use ke_formats::objects::Source;
use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::ObjectId;

use crate::ai;
use crate::area::{self, Area, Arrival, Destination, Module};
use crate::clock::Clock;
use crate::content::{Content, Template};
use crate::event::Signal;
use crate::faction::Factions;
use crate::globals::{Global, Globals};
use crate::object::{Hook, Hooks, Kind, Object, ObjectType, template};
use crate::random::Random;
use crate::turn::Level;
use crate::world::World;

/// Why a module can't be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The content has no module information, or it names no area.
    NoModule,
    /// A file of the area is missing or damaged.
    NoArea(ResRef),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoModule => f.write_str("the module says nothing about its area"),
            Self::NoArea(area) => write!(f, "the files of the area {area} are missing or damaged"),
        }
    }
}

impl Error for OpenError {}

/// Starts a campaign: declares its variables and sets its clock. Then [`open`] the first module.
pub fn begin(world: &mut World, content: &Content) {
    world.globals = declared_globals(content);
    world.factions = content.table("repute").map(Factions::read).unwrap_or_default();
    if let Some(information) = information(content) {
        world.clock = Clock::starting_at(information.start.hour, information.minutes_per_hour);
    }
}

/// What the module says about itself. The file has the same name in every module.
fn information(content: &Content) -> Option<&Ifo> {
    content.get(ResId::new(ResRef::new("module")?, ResType::IFO))
}

/// The name of the area's files. A module has one area.
pub(crate) fn area_name(content: &Content) -> Option<ResRef> {
    information(content)?.areas.first().map(|area| area.name).filter(|name| !name.is_empty())
}

/// Every variable that `globalcat.2da` declares, with 0 or nothing in it.
fn declared_globals(content: &Content) -> Globals {
    let mut globals = Globals::default();
    let Some(table) = content.table("globalcat") else { return globals };
    let (name, kind) = (table.column("name"), table.column("type"));
    for row in 0..table.rows() {
        let value = match table.text(row, kind).unwrap_or_default().to_ascii_lowercase().as_str() {
            "number" => Global::Number(0),
            "boolean" => Global::Boolean(false),
            "string" => Global::String(Default::default()),
            "location" => Global::Location(Default::default()),
            _ => continue,
        };
        if let Some(name) = table.text(row, name) {
            globals.declare(name, value);
        }
    }
    globals
}

/// Replaces the area by that of the module in `content`, which is the destination, and makes all its objects. The party
/// arrives a little later, when everybody there has come to life.
///
/// # Errors
///
/// Fails when the module or its area can't be read. The world is unchanged then.
pub fn open(world: &mut World, content: &Content, destination: &Destination) -> Result<(), OpenError> {
    let information = information(content).ok_or(OpenError::NoModule)?;
    let area_name = area_name(content).ok_or(OpenError::NoModule)?;
    let header: &Are = content.get(ResId::new(area_name, ResType::ARE)).ok_or(OpenError::NoArea(area_name))?;
    let objects: &Git = content.get(ResId::new(area_name, ResType::GIT)).ok_or(OpenError::NoArea(area_name))?;

    clear(world);
    world.destination = None;
    let mut module = Object::new(Kind::Module, content.encode(&information.tag));
    module.hooks = module_hooks(&information.scripts);
    world.module = Module {
        name: destination.module,
        title: content.words(&information.name, Gender::Male),
        object: world.objects.add(module),
        entry: information.entry_position,
        entry_direction: information.entry_direction.extend(0.0),
        opening: true,
    };
    let mut area = Object::new(Kind::Area, content.encode(&header.tag));
    area.hooks = template::hooks([
        (Hook::Enter, header.scripts.on_enter),
        (Hook::Exit, header.scripts.on_exit),
        (Hook::Heartbeat, header.scripts.on_heartbeat),
        (Hook::UserDefined, header.scripts.on_user_defined),
    ]);
    world.area = Area { name: area_name, object: world.objects.add(area), ..Area::default() };
    add_objects(world, content, objects);
    // Only waypoints count, not doors with the same tag (K1 0x004b3d10).
    let same_tag = world.objects.by_tag(destination.waypoint.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    let mut waypoints = same_tag.filter(|object| object.object_type() == ObjectType::Waypoint);
    if let Some(waypoint) = waypoints.next() {
        (world.module.entry, world.module.entry_direction) = (waypoint.position(), waypoint.orientation);
    }
    world.events.signal(world.clock.now(), world.module.object, world.module.object, Signal::ModuleLoad);
    Ok(())
}

fn module_hooks(scripts: &ModuleScripts) -> Hooks {
    let ModuleScripts {
        on_heartbeat,
        on_user_defined,
        on_client_enter,
        on_client_leave,
        on_activate_item,
        on_acquire_item,
        on_lose_item,
        on_equip_item,
        on_load,
        on_start,
        on_player_death,
        on_player_dying,
        on_player_respawn,
        on_player_rest,
        on_player_level_up,
    } = *scripts;
    template::hooks([
        (Hook::Heartbeat, on_heartbeat),
        (Hook::UserDefined, on_user_defined),
        (Hook::PlayerEnter, on_client_enter),
        (Hook::PlayerLeave, on_client_leave),
        (Hook::ActivateItem, on_activate_item),
        (Hook::AcquireItem, on_acquire_item),
        (Hook::LoseItem, on_lose_item),
        (Hook::EquipItem, on_equip_item),
        (Hook::ModuleLoad, on_load),
        (Hook::ModuleStart, on_start),
        (Hook::PlayerDeath, on_player_death),
        (Hook::PlayerDying, on_player_dying),
        (Hook::SpawnButton, on_player_respawn),
        (Hook::PlayerRest, on_player_rest),
        (Hook::PlayerLevelUp, on_player_level_up),
    ])
}

/// Makes everything that is in an area, in the order of the original (K1 0x0050dd80).
fn add_objects(world: &mut World, content: &Content, area: &Git) {
    add_all(world, content, &area.creatures, |from, place, random| {
        let mut creature = template::creature(from, content, random)?.at(place.position);
        creature.orientation = place.orientation;
        Some(creature)
    });
    add_all(world, content, &area.items, |from, place, _| template::item(from, content).at(place.position));
    add_all(world, content, &area.doors, |from, place, _| {
        let mut door = template::door(from, content).at(place.position);
        door.orientation = template::bearing(place.bearing);
        // K2 can give each its own name (K2 0x00619e60).
        match &place.k2_tag {
            Some(tag) if content.game() == Game::K2 => door.tagged(content.encode(tag)),
            _ => door,
        }
    });
    add_all(world, content, &area.triggers, |from, place, _| {
        let mut trigger = template::trigger(from, content).at(place.position);
        if let Some(part) = trigger.trigger_mut() {
            part.outline = place.corners.iter().map(|corner| place.position + *corner).collect();
        }
        trigger
    });
    add_all(world, content, &area.encounters, |from, place, _| template::encounter(from, content).at(place.position));
    for entry in &area.waypoints {
        add(world, template::waypoint(&entry.waypoint, content));
    }
    add_all(world, content, &area.sounds, |from, place, _| template::sound(from, content).at(place.position));
    add_all(world, content, &area.placeables, |from, place, _| {
        let mut placeable = template::placeable(from, content).at(place.position);
        placeable.orientation = template::bearing(place.bearing);
        placeable
    });
    add_all(world, content, &area.stores, |from, place, _| {
        let mut store = template::store(from, content).at(place.position);
        store.orientation = place.orientation;
        store
    });
}

/// Makes the objects of a list. An entry whose template is missing or makes no sense makes none.
fn add_all<T: Template, P, O: Into<Option<Object>>>(
    world: &mut World,
    content: &Content,
    list: &[Placed<T, P>],
    make: impl Fn(&T, &P, &mut Random) -> O,
) {
    for entry in list {
        let Some(from) = content.source(&entry.source) else { continue };
        let Some(mut object) = make(from, &entry.place, &mut world.random.turns).into() else { continue };
        if let Source::Template(name) = &entry.source {
            object.template = *name;
        }
        add(world, object);
    }
}

fn add(world: &mut World, object: Object) {
    let id = world.add(object);
    area::enter(world, id, Arrival::New);
}

/// Takes everything out of the world that belongs to the old module. The party stays, but stands nowhere.
fn clear(world: &mut World) {
    let party = world.party.members().to_vec();
    for id in &party {
        world.objects.unplace(*id);
    }
    world.objects.retain(|object| party.contains(&object.id()));
    world.turns.retain(|id| party.contains(&id));
    world.events.clear();
}

/// Lets the party arrive once everybody in the area has come to life.
///
/// The original goes on with the area while the player's side still loads, usually for some seconds, and which
/// creatures come to life before the player arrives depends on the speed of the computer. Here it is always all.
pub(crate) fn finish_opening(world: &mut World, content: &Content) {
    let all_live = world.objects.of_type(ObjectType::Creature).all(|object| {
        !world.objects.placed().contains(&object.id())
            || object.creature().is_some_and(|creature| creature.routine.spawned)
    });
    if !world.module.opening || !all_live {
        return;
    }
    world.module.opening = false;
    let (entry, direction) = (world.module.entry, world.module.entry_direction);
    let player = world.party.player;
    if world.objects.contains(player) {
        world.events.signal(world.clock.now(), player, world.module.object, Signal::PlayerEnter(player));
    }
    for id in world.party.members().to_vec() {
        world.objects.set_position(id, entry);
        if let Some(object) = world.objects.get_mut(id) {
            object.orientation = direction;
        }
        area::enter(world, id, Arrival::New);
    }
    ai::look_around(world, content, player);
}

/// The scripts of every character that the player makes, in both games (K1 0x006123e0).
const PLAYER_HOOKS: [(Hook, &str); 10] = [
    (Hook::Heartbeat, "k_hen_heartbt01"),
    (Hook::Notice, "k_hen_percept01"),
    (Hook::SpellCastAt, "k_def_spellat01"),
    (Hook::Attacked, "k_hen_attacked01"),
    (Hook::Damaged, "k_def_damage01"),
    (Hook::EndRound, "k_hen_combend01"),
    (Hook::Dialogue, "k_hen_dialogue01"),
    (Hook::Spawn, "k_hen_spawn01"),
    (Hook::UserDefined, "k_def_userdef01"),
    (Hook::Blocked, "k_def_blocked01"),
];

/// Adds the character that the player made. It joins the party and arrives with the next module.
pub fn add_player(world: &mut World, mut character: Object) -> ObjectId {
    for (hook, script) in PLAYER_HOOKS {
        character.hooks.set(hook, ResRef::new(script).unwrap_or_default());
    }
    let id = world.add(character);
    world.party.player = id;
    world.party.join(id);
    // Its turns come before those of everybody else from the start (K1 0x004f1c40).
    world.turns.set(id, Level::Party);
    id
}
