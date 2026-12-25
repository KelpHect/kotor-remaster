//! Opening a module: every object of its area is made, then the player arrives.

use std::error::Error;
use std::fmt;

use ke_formats::gff::{Gender, Struct};
use ke_formats::{ResRef, ResType};
use ke_frame::ObjectId;
use ke_math::Vec3;

use crate::ai;
use crate::area::{self, Area, Arrival, Destination, Module};
use crate::clock::Clock;
use crate::content::Content;
use crate::event::Signal;
use crate::faction::Factions;
use crate::globals::{Global, Globals};
use crate::object::{Hook, Object, ObjectType, template};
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

/// A list of an area file.
struct List {
    label: &'static str,
    /// The number of its structs. The original passes over others.
    id: u32,
    kind: ObjectType,
    /// The field that names the template and its type, for objects that come from one.
    template: Option<(&'static str, ResType)>,
}

/// The lists in the order in which the original makes their objects (K1 0x0050dd80).
const LISTS: [List; 9] = [
    List::of("Creature List", 4, ObjectType::Creature, ResType::UTC),
    List::of("List", 0, ObjectType::Item, ResType::UTI),
    List::of("Door List", 8, ObjectType::Door, ResType::UTD),
    List::of("TriggerList", 1, ObjectType::Trigger, ResType::UTT),
    List::of("Encounter List", 7, ObjectType::Encounter, ResType::UTE),
    // Waypoints have a template, too, but the original only looks into the area file (K1 0x00505360).
    List { label: "WaypointList", id: 5, kind: ObjectType::Waypoint, template: None },
    List::of("SoundList", 6, ObjectType::Sound, ResType::UTS),
    List::of("Placeable List", 9, ObjectType::Placeable, ResType::UTP),
    List { label: "StoreList", id: 11, kind: ObjectType::Store, template: Some(("ResRef", ResType::UTM)) },
];

impl List {
    const fn of(label: &'static str, id: u32, kind: ObjectType, template: ResType) -> Self {
        Self { label, id, kind, template: Some(("TemplateResRef", template)) }
    }
}

/// Starts a campaign: declares its variables and sets its clock. Then [`open`] the first module.
pub fn begin(world: &mut World, content: &Content) {
    world.globals = declared_globals(content);
    world.factions = content.table("repute").map(Factions::read).unwrap_or_default();
    if let Some(information) = information(content) {
        let byte = |label: &str| information.u8(label).unwrap_or_default();
        world.clock = Clock::starting_at(byte("Mod_StartHour"), byte("Mod_MinPerHour"));
    }
}

/// What the module says about itself. The file has the same name in every module.
fn information(content: &Content) -> Option<&Struct> {
    content.structure(ResRef::new("module")?, ResType::IFO)
}

/// The name of the area's files. A module has one area.
pub(crate) fn area_name(content: &Content) -> Option<ResRef> {
    information(content)?.list("Mod_Area_list").first()?.resref("Area_Name")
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
    let header = content.structure(area_name, ResType::ARE).ok_or(OpenError::NoArea(area_name))?;
    let objects = content.structure(area_name, ResType::GIT).ok_or(OpenError::NoArea(area_name))?;

    clear(world);
    world.destination = None;
    let number = |label: &str| information.f32(label).unwrap_or_default();
    let module = Object::new(
        crate::object::Kind::Module,
        ke_script::Text::new(information.string("Mod_Tag").unwrap_or_default()),
    );
    world.module = Module {
        name: destination.module,
        title: information.loc_string("Mod_Name").map(|name| content.words(name, Gender::Male)).unwrap_or_default(),
        object: world.objects.add(with_hooks(module, information)),
        entry: Vec3::new(number("Mod_Entry_X"), number("Mod_Entry_Y"), number("Mod_Entry_Z")),
        // A module without a direction looks along +X (K1 0x004c9050).
        entry_direction: information
            .f32("Mod_Entry_Dir_Y")
            .map_or(Vec3::X, |y| Vec3::new(number("Mod_Entry_Dir_X"), y, 0.0)),
        opening: true,
    };
    let area = template::read(ObjectType::Area, header, content, &mut world.random.turns);
    world.area = Area { name: area_name, object: world.objects.add(area), ..Area::default() };
    let from_templates = objects.u8("UseTemplates") == Some(1);
    for list in &LISTS {
        for entry in objects.list(list.label).iter().filter(|entry| entry.id == list.id) {
            if let Some(object) = make(world, content, list, entry, from_templates) {
                let id = world.add(object);
                area::enter(world, id, Arrival::New);
            }
        }
    }
    // Only waypoints count, not doors with the same tag (K1 0x004b3d10).
    let same_tag = world.objects.by_tag(destination.waypoint.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    let mut waypoints = same_tag.filter(|object| object.object_type() == ObjectType::Waypoint);
    if let Some(waypoint) = waypoints.next() {
        (world.module.entry, world.module.entry_direction) = (waypoint.position(), waypoint.orientation);
    }
    world.events.signal(world.clock.now(), world.module.object, world.module.object, Signal::ModuleLoad);
    Ok(())
}

fn with_hooks(mut object: Object, from: &Struct) -> Object {
    object.hooks = template::hooks(from);
    object
}

/// The object of an entry. An entry whose template is missing makes none.
fn make(world: &mut World, content: &Content, list: &List, entry: &Struct, from_templates: bool) -> Option<Object> {
    // Doors look for their template even when the others don't (K1 0x0058c5f0).
    let template = list.template.filter(|_| from_templates || list.kind == ObjectType::Door);
    let name = template.and_then(|(label, _)| entry.resref(label));
    let source = match template {
        Some((_, kind)) => content.structure(name?, kind)?,
        None => entry,
    };
    let mut object = template::read(list.kind, source, content, &mut world.random.turns);
    object.template = name.unwrap_or_default();
    let mut object = template::place(object, entry);
    let position = object.position();
    if let Some(trigger) = object.trigger_mut() {
        let corner = |point: &Struct| {
            let part = |label: &str| point.f32(label).unwrap_or_default();
            position + Vec3::new(part("PointX"), part("PointY"), part("PointZ"))
        };
        trigger.outline = entry.list("Geometry").iter().map(corner).collect();
    }
    Some(object)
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
