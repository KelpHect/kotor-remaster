//! Going from module to module: every object of the new area is made or comes back as the party left it, then the player
//! arrives.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

use ke_formats::area::{Are, EncounterPlace, Git, Placed};
use ke_formats::gff::Gender;
use ke_formats::ifo::{Ifo, ModuleScripts};
use ke_formats::objects::{Link, Source};
use ke_formats::{Game, ResId, ResRef, ResType, Walkmesh};
use ke_frame::{ObjectId, SoundEvent, Words};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Text;

use crate::ai::{self, Reward, Routine};
use crate::ambience::{self, Daytime};
use crate::animation::Scenery;
use crate::area::{self, Area, Arrival, Destination, Module};
use crate::cinema::{self, Fade};
use crate::clock::{Clock, Time};
use crate::content::Content;
use crate::dialogue;
use crate::effect;
use crate::encounter::Spot;
use crate::event::{Event, Events, Last, Signal, What};
use crate::faction::Factions;
use crate::globals::{Global, Globals};
use crate::item::{self, Furnish, News};
use crate::map::Explored;
use crate::minigame::pazaak;
use crate::object::{Ghosts, Hook, Hooks, Kind, Object, ObjectType, look, template};
use crate::party;
use crate::random::Random;
use crate::save::Numbers;
use crate::script::Ctx;
use crate::target::Target;
use crate::trap::{self, Watch};
use crate::trigger::{self, Region};
use crate::turn::Level;
use crate::world::World;

/// How far the visit of a module is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Stage {
    /// The area is still coming to life and the party hasn't arrived.
    Opening,
    /// The party is there.
    #[default]
    Open,
    /// The party is on its way to another module, and the area has heard of it.
    Left,
}

/// Where a door or a trigger leads.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Passage {
    /// The module on the other side. Without one nobody gets through: the games have no ways inside of an area.
    pub module: ResRef,
    /// The tag of the waypoint to arrive at.
    pub target: Text,
    /// Whether it says itself that this is a waypoint, and not a door.
    pub is_to_waypoint: bool,
    /// What the player reads about it.
    pub name: Words,
}

impl Passage {
    /// The way of a door, unless it leads nowhere (K1 0x005890d0).
    pub(crate) fn of_door(link: &Link, content: &Content) -> Option<Self> {
        matches!(link.kind, 1 | 2).then(|| Self::read(link, content))
    }

    /// The way of a trigger whose kind says that it is one.
    pub(crate) fn read(link: &Link, content: &Content) -> Self {
        Self {
            module: link.module,
            target: link.target.as_str().into(),
            is_to_waypoint: link.kind == 2,
            name: content.phrase(&link.destination, Gender::Male),
        }
    }
}

/// What the world remembers of modules that the party has left.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Visits {
    /// The modules.
    pub modules: BTreeMap<ResRef, Arc<Visited>>,
    /// What the factions thought of each other when the party left the last one of these.
    factions: Option<Factions>,
}

impl Visits {
    /// Notes what the factions think of each other, for modules that aren't kept.
    pub(crate) fn keep_factions(&mut self, factions: Factions) {
        self.factions = Some(factions);
    }
}

/// A module that the party has left, as it finds it when it comes back.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Visited {
    /// Its area.
    area: Area,
    /// Everything that belongs to it, in the order in which it comes back. The module and the area are the first two.
    objects: Vec<Object>,
    /// Which of the objects stood in the area.
    placed: Vec<ObjectId>,
    /// What was about to happen. Mostly the clock goes on while the party is away, and then it is late.
    events: Events,
    /// The clock as the party left.
    clock: Clock,
    /// The words that scripts have set for texts such as `<CUSTOM10>` (K1 0x004c7050, 0x004c9050).
    tokens: BTreeMap<i32, Text>,
}

impl Visited {
    /// A world in which there is nothing but this module, as the party left it.
    pub(crate) fn alone(&self) -> World {
        let Self { area, objects, placed, events, clock, tokens } = self.clone();
        let mut world = World::new(0);
        world.module.object = objects.first().map(Object::id).unwrap_or_default();
        objects.into_iter().for_each(|object| world.objects.put_back(object));
        world.objects.stand(placed);
        (world.area, world.events, world.clock, world.dialogue.tokens) = (area, events, clock, tokens);
        world
    }
}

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
    world.factions = first_factions(content);
    world.supplies.cards = pazaak::first_cards(content.game());
    if let Some(information) = information(content) {
        world.clock = Clock::starting_at(information.start.hour, information.minutes_per_hour);
    }
}

/// What the factions think of each other before anybody has changed it.
fn first_factions(content: &Content) -> Factions {
    content.table("repute").map(Factions::read).unwrap_or_default()
}

/// What the module says about itself. The file has the same name in every module.
fn information(content: &Content) -> Option<&Ifo> {
    content.get(ResId::new(ResRef::new("module")?, ResType::IFO))
}

/// Where the module begins for a party that comes from nowhere in particular, and which way it looks then.
pub(crate) fn start(content: &Content) -> Option<(Vec3, Vec3)> {
    information(content).map(|information| (information.entry_position, information.entry_direction.extend(0.0)))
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

/// Replaces the area by that of the module in `content`, which is the destination. All its objects are made, or come back if
/// the party was there before. The party arrives a little later, when everybody there has come to life.
///
/// # Errors
///
/// Fails when the module or its area can't be read. The world is unchanged then.
pub fn open(world: &mut World, content: &Content, destination: &Destination) -> Result<(), OpenError> {
    open_at(world, content, destination, None)
}

/// The same, at a time that a saved game says.
pub(crate) fn open_at(
    world: &mut World,
    content: &Content,
    destination: &Destination,
    time: Option<Time>,
) -> Result<(), OpenError> {
    let information = information(content).ok_or(OpenError::NoModule)?;
    let area_name = area_name(content).ok_or(OpenError::NoModule)?;
    let header: &Are = content.get(ResId::new(area_name, ResType::ARE)).ok_or(OpenError::NoArea(area_name))?;
    let objects: &Git = content.get(ResId::new(area_name, ResType::GIT)).ok_or(OpenError::NoArea(area_name))?;

    party::leave_module(world);
    leave_behind(world, content, destination.module);
    dialogue::forget(world);
    cinema::leave_module(world);
    (world.destination, world.campaign.is_loaded) = (None, false);
    world.clock.set_minutes_per_hour(information.minutes_per_hour);
    let visited = world.visits.modules.remove(&destination.module).filter(|_| is_kept(content, destination.module));
    let own_time = || visited.as_ref().map(|visited| visited.clock.now()).unwrap_or_default();
    if let Some(time) = time.or_else(|| world.campaign.has_loaded.then(own_time)) {
        world.clock.go_to(time);
    } else if world.module.name.is_empty() {
        // The campaign begins here, however long the player has thought about the character.
        world.clock.advance_to(information.start.hour.into(), 0, 0, 0);
    }
    start_timers(world);
    let object = match visited {
        Some(visited) => come_back(world, Arc::unwrap_or_clone(visited)),
        None => {
            let mut module = Object::new(Kind::Module, content.encode(&information.tag));
            module.hooks = module_hooks(&information.scripts);
            let module = world.objects.add(module);
            // It hears of the items in the area while they are made.
            world.module.object = module;
            make_area(world, content, area_name, header, objects, None);
            add_objects(world, content, objects, None);
            module
        }
    };
    world.area.scenery = Scenery::new(world.clock.step());
    world.module.stage = Stage::Opening;
    party::enter_module(world, content);
    world.module = Module {
        name: destination.module,
        title: content.words(&information.name, Gender::Male),
        object,
        entry: information.entry_position,
        entry_direction: information.entry_direction.extend(0.0),
        dawn: information.dawn_hour,
        dusk: information.dusk_hour,
        daytime: Daytime::default(),
        stage: Stage::Opening,
        news: News::default(),
    };
    world.module.daytime = Daytime::now(&world.clock, &world.module);
    // Only waypoints count, not doors with the same tag (K1 0x004b3d10).
    let same_tag = world.objects.by_tag(destination.waypoint.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    let mut waypoints = same_tag.filter(|object| object.object_type() == ObjectType::Waypoint);
    if let Some(waypoint) = waypoints.next() {
        (world.module.entry, world.module.entry_direction) = (waypoint.position(), waypoint.orientation);
    }
    world.events.signal(world.clock.now(), object, object, Signal::ModuleLoad);
    Ok(())
}

/// The files of a module in a saved game.
pub(crate) struct Saved {
    pub(crate) information: Ifo,
    pub(crate) header: Are,
    pub(crate) objects: Git,
}

impl Saved {
    /// Makes the module and everything in it, with the numbers that they have in the save, in a world where nothing is yet.
    /// What goes on with them is still to come.
    pub(crate) fn make(&self, world: &mut World, content: &Content, numbers: &mut Numbers) -> Result<(), OpenError> {
        let area = self.information.areas.first().ok_or(OpenError::NoModule)?;
        let mut module = Object::new(Kind::Module, content.encode(&self.information.tag));
        module.hooks = module_hooks(&self.information.scripts);
        let module = module.numbered(numbers.find(ObjectId::SELF));
        world.module.object = module.id();
        world.objects.put_back(module);
        world.clock.set_minutes_per_hour(self.information.minutes_per_hour);
        let number = numbers.find(ObjectId::new(area.object));
        make_area(world, content, area.name, &self.header, &self.objects, Some(number));
        add_objects(world, content, &self.objects, Some(numbers));
        Ok(())
    }
}

/// Makes the area itself. In a saved game it has a number already.
fn make_area(
    world: &mut World,
    content: &Content,
    name: ResRef,
    header: &Are,
    objects: &Git,
    number: Option<ObjectId>,
) {
    let mut area = Object::new(Kind::Area, content.encode(&header.tag));
    area.hooks = template::hooks([
        (Hook::Enter, header.scripts.on_enter),
        (Hook::Exit, header.scripts.on_exit),
        (Hook::Heartbeat, header.scripts.on_heartbeat),
        (Hook::UserDefined, header.scripts.on_user_defined),
    ]);
    let object = match number {
        Some(number) => {
            world.objects.put_back(area.numbered(number));
            number
        }
        None => world.objects.add(area),
    };
    let (music, background) = ambience::tracks(&objects.properties);
    let (restricted, unescapable) = (header.restrict_mode, header.unescapable);
    let (is_transit_off, reward) = (header.disable_transit, Reward::read(header, &objects.properties));
    let area = Area { name, object, music, background, reward, ..Area::default() };
    world.area = Area { restricted, unescapable, is_transit_off, ..area };
    world.area.explored = Explored::new(world, content, objects.explored.as_ref());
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
fn add_objects(world: &mut World, content: &Content, area: &Git, mut numbers: Option<&mut Numbers>) {
    add_all(world, content, &mut numbers, &area.creatures, |from, place, random| {
        let mut creature = template::creature(from, content, random)?.at(place.position);
        creature.orientation = place.orientation;
        Some(creature)
    });
    add_all(world, content, &mut numbers, &area.items, |from, place, _| {
        template::item(from, content).at(place.position)
    });
    // Where a way out leads is said by the area, not by the template (K1 0x0050a350, 0x0058c5f0).
    let doors = add_all(world, content, &mut numbers, &area.doors, |from, place, _| {
        let mut door = template::door(from, content).at(place.position);
        door.orientation = template::bearing(place.bearing);
        if let Some(part) = door.door_mut() {
            (part.bearing, part.passage) = (place.bearing, Passage::of_door(&place.link, content));
        }
        // K2 can give each its own name (K2 0x00619e60).
        match &place.k2_tag {
            Some(tag) if content.game() == Game::K2 => door.tagged(content.encode(tag)),
            _ => door,
        }
    });
    for (id, _) in doors {
        if let Some(outline) = world.objects.get(id).and_then(|door| doorway(content, door)) {
            world.area.regions.push(Region::new(id, outline));
        }
    }
    let triggers = add_all(world, content, &mut numbers, &area.triggers, |from, place, _| {
        let mut trigger = template::trigger(from, content).at(place.position);
        if let Some(passage) = trigger.trigger_mut().and_then(|trigger| trigger.passage.as_mut()) {
            *passage = Passage::read(&place.link, content);
        }
        trigger
    });
    let around = |place: Vec3, corners: &[Vec3]| corners.iter().map(|corner| place + *corner).collect();
    for (id, place) in triggers {
        let outline = around(place.position, &place.corners);
        if let Some(trigger) = world.objects.get(id) {
            let region = trap::region(trigger, content, outline);
            world.area.regions.push(region);
        }
        if let Some(numbers) = numbers.as_deref_mut() {
            trap::renumber(world, id, |creator| numbers.find(creator));
        }
    }
    let make = |from: &_, place: &EncounterPlace, _: &mut _| {
        let mut encounter = template::encounter(from, content).at(place.position);
        if let Some(part) = encounter.encounter_mut() {
            part.spots = place.spawn_points.iter().map(Spot::read).collect();
        }
        encounter
    };
    for (id, place) in add_all(world, content, &mut numbers, &area.encounters, make) {
        world.area.regions.push(Region::new(id, around(place.position, &place.corners)));
    }
    for entry in &area.waypoints {
        let waypoint = template::waypoint(&entry.waypoint, content);
        if let Some(id) = take_in(world, waypoint, numbers.as_deref(), entry.object) {
            area::enter(world, id, Arrival::Quiet);
        }
    }
    add_all(world, content, &mut numbers, &area.sounds, |from, place, _| {
        template::sound(from, content).at(place.position)
    });
    add_all(world, content, &mut numbers, &area.placeables, |from, place, _| {
        let mut placeable = template::placeable(from, content).at(place.position);
        placeable.orientation = template::bearing(place.bearing);
        if let Some(part) = placeable.placeable_mut() {
            part.bearing = place.bearing;
        }
        placeable
    });
    add_all(world, content, &mut numbers, &area.stores, |from, place, _| {
        let mut store = template::store(from, content).at(place.position);
        store.orientation = place.orientation;
        store
    });
}

/// Makes the objects of a list, and gives back their numbers and what the area says about them. An entry whose template is
/// missing or makes no sense makes none.
fn add_all<'a, T: Furnish, P, O: Into<Option<Object>>>(
    world: &mut World,
    content: &Content,
    numbers: &mut Option<&mut Numbers>,
    list: &'a [Placed<T, P>],
    make: impl Fn(&T, &P, &mut Random) -> O,
) -> Vec<(ObjectId, &'a P)> {
    let mut added = Vec::new();
    for entry in list {
        let Some(from) = content.source(&entry.source) else { continue };
        let Some(mut object) = make(from, &entry.place, &mut world.random.turns).into() else { continue };
        if let Source::Template(name) = &entry.source {
            object.template = *name;
        }
        let Some(id) = take_in(world, object, numbers.as_deref(), entry.object) else { continue };
        let first_item = world.objects.next_number();
        from.furnish(world, content, id);
        // In a saved game everything was there before, and the area has heard of it.
        let arrival = if let Some(numbers) = numbers.as_deref_mut() {
            numbers.note_items(first_item, &from.numbers());
            Arrival::Quiet
        } else {
            Arrival::New
        };
        area::enter(world, id, arrival);
        added.push((id, &entry.place));
    }
    added
}

/// Takes in an object of the area. In a saved game it has a number already. When that is taken, the file is damaged and the
/// object is left out.
fn take_in(world: &mut World, object: Object, numbers: Option<&Numbers>, number: u32) -> Option<ObjectId> {
    let Some(numbers) = numbers else { return Some(world.add(object)) };
    let id = Some(numbers.find(ObjectId::new(number))).filter(|id| id.is_valid() && !world.objects.contains(*id))?;
    world.put_back(object.numbered(id));
    Some(id)
}

/// The ground under a closed door: a rectangle around its mesh, turned with it (K1 0x00588940, 0x00596e40).
fn doorway(content: &Content, object: &Object) -> Option<Vec<Vec3>> {
    let table = content.table("genericdoors")?;
    let model = table.text(usize::try_from(object.door()?.appearance).ok()?, table.column("modelname"))?;
    let mesh: &Arc<Walkmesh> = content.get(ResId::new(ResRef::new(&format!("{model}0"))?, ResType::DWK))?;
    let (first, others) = mesh.vertices.split_first()?;
    let bounds = |(min, max): (Vec3, Vec3), vertex: &Vec3| (min.min(*vertex), max.max(*vertex));
    let (min, max) = others.iter().fold((*first, *first), bounds);
    let corners = [(min.x, max.y), (min.x, min.y), (max.x, min.y), (max.x, max.y)];
    // A door that isn't turned looks along +Y.
    let ahead = object.orientation;
    let place = |(x, y): (f32, f32)| {
        let corner = Vec3::new(x, y, min.z) + mesh.position;
        let turned =
            Vec3::new(corner.x * ahead.y + corner.y * ahead.x, corner.y * ahead.y - corner.x * ahead.x, corner.z);
        object.position() + turned
    };
    Some(corners.map(place).to_vec())
}

/// The order in which the original makes the objects of a stored module again (K1 0x0050dd80).
const COMING_BACK: [ObjectType; 12] = {
    use ObjectType::*;
    [Module, Area, Creature, Item, Door, Trigger, Encounter, Waypoint, Sound, Placeable, Store, AreaOfEffect]
};

/// Takes everything out of the world that belongs to the module. Most modules are kept for the time when the party comes
/// back. The player's character stays, but stands nowhere.
fn leave_behind(world: &mut World, content: &Content, next: ResRef) {
    let player = world.party.player;
    world.objects.unplace(player);
    if let Some(object) = world.objects.get_mut(player) {
        start_anew(object, &mut world.random.turns);
        object.tasks.clear();
        if let Some(creature) = object.creature_mut() {
            creature.routine.senses.forget(|_| true);
        }
    }
    let mut visited = pack(world);
    // When the party comes back, everybody is put into the area anew and has noticed nobody (K1 0x004fa100, 0x004f0fd0).
    for creature in visited.objects.iter_mut().filter_map(Object::creature_mut) {
        creature.routine.senses.forget(|_| true);
    }
    let name = world.module.name;
    if !name.is_empty() && is_kept(content, name) {
        world.visits.modules.insert(name, Arc::new(visited));
        world.visits.factions = Some(world.factions.clone());
    } else {
        // What changed between the factions there is forgotten with the module (K1 0x004c3960, 0x004c9050).
        world.factions = world.visits.factions.clone().unwrap_or_else(|| first_factions(content));
    }
    for name in forgotten(content, next) {
        world.visits.modules.remove(&name);
    }
}

/// Takes the module and everything that belongs to it out of the world.
pub(crate) fn pack(world: &mut World) -> Visited {
    let mut objects = Vec::new();
    let placed = world.objects.placed().to_vec();
    for kind in COMING_BACK {
        let is_placed = |object: &&Object| placed.contains(&object.id());
        let standing =
            placed.iter().filter_map(|id| world.objects.get(*id)).filter(|object| object.object_type() == kind);
        let others = world.objects.of_type(kind).filter(|object| !is_placed(object) && !travels(world, object));
        let ids: Vec<ObjectId> = standing.chain(others).map(Object::id).collect();
        objects.extend(ids.into_iter().filter_map(|id| world.objects.remove(id)));
    }
    world.turns.retain(|id| world.objects.contains(id));
    world.ghosts = Ghosts::default();
    let events = std::mem::take(&mut world.events);
    let area = std::mem::take(&mut world.area);
    let tokens = std::mem::take(&mut world.dialogue.tokens);
    Visited { area, objects, placed, events, clock: world.clock.clone(), tokens }
}

/// Everything that goes with the party is made anew in the original, so nothing waits for a time of the last module there.
/// Effects are the exception: they end when they would have ended (K1 0x004d1be0).
fn start_timers(world: &mut World) {
    let player = world.party.player;
    if let Some(object) = world.objects.get_mut(player) {
        object.animation.hurry();
    }
    effect::come_along(world, player);
    item::start_timers(world);
    world.messages.forget_remarks();
    world.party.summary.start_timers(world.clock.now());
    world.target = Target::default();
}

/// Whether an object goes with the party.
fn travels(world: &World, object: &Object) -> bool {
    let party = &world.party;
    let is_shared = |id| world.supplies.items.contains(id);
    party.contains(object.id())
        || object.item().is_some_and(|item| party.contains(item.holder) || is_shared(object.id()))
}

/// Whether the game remembers what happened in a module (K1 0x004b20e0).
fn is_kept(content: &Content, module: ResRef) -> bool {
    let find = || {
        let table = content.table("modulesave")?;
        table.int(table.row(module.as_str())?, table.column("includeinsave"))
    };
    find().is_none_or(|kept| kept != 0)
}

/// The modules that are forgotten when the party comes to this one, because the story has left them behind
/// (K1 0x004b2380).
fn forgotten(content: &Content, module: ResRef) -> Vec<ResRef> {
    let find = || {
        let table = content.table("modulesave")?;
        let (group, name) = (table.column("savegroup"), table.column("modulename"));
        let forgotten = table.int(table.row(module.as_str())?, table.column("deletesavegrouponenter"))?;
        let rows = (0..table.rows()).filter(|row| table.int(*row, group) == Some(forgotten));
        Some(rows.filter_map(|row| ResRef::new(table.text(row, name)?)).collect())
    };
    find().unwrap_or_default()
}

/// Puts a module back into the world as the party left it, and gives back its object.
fn come_back(world: &mut World, visited: Visited) -> ObjectId {
    let Visited { mut area, objects, placed, events, tokens, .. } = visited;
    let mut regions = std::mem::take(&mut area.regions);
    area.occupied = false;
    ambience::forget_plays(&mut area);
    (world.area, world.events, world.dialogue.tokens) = (area, events, tokens);
    let module = objects.first().map(Object::id).unwrap_or_default();
    for mut object in objects {
        let id = object.id();
        let was_spawned = object.creature().is_some_and(|creature| creature.routine.spawned);
        start_anew(&mut object, &mut world.random.turns);
        if let Some(creature) = object.creature_mut() {
            creature.routine.spawned = was_spawned;
        }
        world.put_back(object);
        if placed.contains(&id) {
            area::enter(world, id, Arrival::Quiet);
            world.area.regions.extend(regions.extract_if(.., |region| region.object == id));
        }
    }
    module
}

/// Lets an object forget what the original doesn't store (K1 0x00500610, 0x004cec50): the rhythm of its heartbeat, its last
/// events and whose ground it stands on. Members of the party even run their scripts for coming to life again.
pub(crate) fn start_anew(object: &mut Object, random: &mut Random) {
    let Last { entering, exiting, .. } = object.last;
    (object.heartbeat, object.last) = (None, Last::default());
    if object.encounter().is_some() {
        // Of these it does store who came and went last (K1 0x00591350).
        (object.last.entering, object.last.exiting) = (entering, exiting);
    }
    if let Some(creature) = object.creature_mut() {
        creature.inside.clear();
        (creature.watch, creature.goods.rests_until) = (Watch::default(), None);
        let senses = std::mem::take(&mut creature.routine.senses);
        creature.routine = Routine::new(random);
        creature.routine.senses = senses;
    }
}

/// Lets the party arrive once everybody in the area has come to life.
///
/// The original goes on with the area while the player's side still loads, usually for some seconds, and which
/// creatures come to life before the player arrives depends on the speed of the computer. Here it is always all.
pub(crate) fn finish_opening(ctx: &mut Ctx<'_>) {
    let world = &mut *ctx.world;
    let all_live = world.objects.of_type(ObjectType::Creature).all(|object| {
        !world.objects.placed().contains(&object.id())
            || object.creature().is_some_and(|creature| creature.routine.spawned)
    });
    if world.module.stage != Stage::Opening || !all_live {
        return;
    }
    // The player's character comes to life before it is in the area.
    let player = world.party.player;
    if world.objects.get(player).and_then(Object::creature).is_some_and(|creature| !creature.routine.spawned) {
        ai::spawn(ctx, player);
    }
    party::arrive(ctx);
    let Ctx { world, content, output, .. } = ctx;
    world.module.stage = Stage::Open;
    dialogue::arrive(world);
    cinema::arrive(world);
    let (entry, direction) = (world.module.entry, world.module.entry_direction);
    if world.objects.contains(player) {
        world.events.signal(world.clock.now(), player, world.module.object, Signal::PlayerEnter(player));
        look::tell_apart(world, content, player);
    }
    // Triggers around the entry hear of it before the area does, also in a loaded game (K1 0x004b3d10, 0x0051b940).
    trigger::jump(world, player, entry);
    if let Some(object) = world.objects.get_mut(player) {
        object.orientation = direction;
    }
    area::enter(world, player, Arrival::New);
    ai::look_around(world, content, player);
    if !world.campaign.is_loaded {
        party::gather(world, content);
    }
    ambience::begin(world, output);
}

/// How long the picture takes to turn dark before the party leaves, in milliseconds.
const FADE: u64 = 500;

/// A creature goes through a door or a trigger that leads to another module (K1 0x0058f140, 0x0058b850).
///
/// Only the leader can take the party there, and only when everybody is near. The picture turns dark first, and nothing
/// else starts a crossing until then.
pub(crate) fn cross(ctx: &mut Ctx<'_>, place: ObjectId, creature: ObjectId) {
    let world = &mut *ctx.world;
    if !is_creature(world, creature) {
        world.area.crossing = None;
        return;
    }
    let leads_somewhere = world.objects.get(place).and_then(Object::passage).is_some_and(|way| !way.module.is_empty());
    let may = !world.dialogue.is_active() && world.party.leader() == creature;
    if !leads_somewhere || world.area.crossing.is_some() || !may {
        return;
    }
    if !is_together(world) {
        // It says that the party has to gather first.
        ctx.run(ResRef::new("k_trg_transfail").unwrap_or_default(), creature);
        return;
    }
    // Nothing has the number 0 (K1 0x00506ac0).
    let number = world.area.last_crossing.checked_add(1).unwrap_or(1);
    (world.area.last_crossing, world.area.crossing) = (number, Some(number));
    world.clock.set_paused(false);
    cinema::fade(world, Fade::to(Vec3::ZERO, 0.0, 0.5));
    let due = world.clock.now() + FADE;
    let what = What::Signal(Signal::Cross(creature, number));
    world.events.post(Event { due, caller: place, target: place, what });
}

/// The picture is dark, and the party leaves at the end of this step, unless its leader has fallen meanwhile.
pub(crate) fn finish_crossing(ctx: &mut Ctx<'_>, place: ObjectId, creature: ObjectId, number: u8) {
    let world = &mut *ctx.world;
    if is_creature(world, creature) && world.area.crossing != Some(number) {
        return;
    }
    world.area.crossing = None;
    let is_up = world.objects.get(creature).is_some_and(|creature| creature.hit_points > 0);
    if !is_up && ctx.content.game() == Game::K2 {
        // K1 leaves it dark (K2 0x00617b40).
        cinema::uncover(world);
    }
    if let Some(passage) = world.objects.get(place).and_then(Object::passage)
        && is_up
    {
        let movies = world.destination.take().map(|destination| destination.movies).unwrap_or_default();
        world.destination = Some(Destination { module: passage.module, waypoint: passage.target.clone(), movies });
    }
}

fn is_creature(world: &World, id: ObjectId) -> bool {
    world.objects.get(id).is_some_and(|object| object.creature().is_some())
}

/// Whether nobody of the party is farther from its leader than 30 metres (K1 0x00635350).
pub(crate) fn is_together(world: &World) -> bool {
    let place = |id: ObjectId| world.objects.get(id).map(Object::position);
    let Some(leader) = place(world.party.leader()) else { return false };
    world.party.members().iter().filter_map(|id| place(*id)).all(|other| other.distance_squared(leader) <= 900.0)
}

/// Lets the area hear that the party leaves it, once it has somewhere to go (K1 0x004b4f50).
pub(crate) fn leave(ctx: &mut Ctx<'_>) {
    let (player, area) = (ctx.world.party.player, ctx.world.area.object);
    let Some(destination) = &ctx.world.destination else { return };
    if !ctx.content.has_module(destination.module) {
        // Some scripts name modules that the game doesn't have. Nothing happens then (K1 0x004ba920).
        ke_log::warn!("there is no module {}", destination.module);
        ctx.world.destination = None;
        return;
    }
    if ctx.world.module.stage == Stage::Left {
        return;
    }
    ctx.world.module.stage = Stage::Left;
    if !ctx.world.objects.placed().contains(&player) {
        return;
    }
    if let Some(area) = ctx.world.objects.get_mut(area) {
        area.last.exiting = player;
    }
    ctx.run_hook(area, Hook::Exit);
    ctx.output.sounds.push(SoundEvent::LeaveArea);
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
    // Scripts of K2 know its level and its alignment by two numbers of the campaign (K2 0x006305e0, 0x008faca0).
    if let Some(sheet) = character.creature().map(|creature| &creature.sheet) {
        world.globals.set("G_PC_LEVEL", Global::Number(sheet.level() as i8));
        world.globals.set("G_PC_Align_Val", Global::Number(sheet.alignment.value() as i8));
    }
    let id = world.add(character);
    world.party.player = id;
    world.party.join(id);
    // Its turns come before those of everybody else from the start (K1 0x004f1c40).
    world.turns.set(id, Level::Party);
    id
}
