//! The modules in a save: each is an archive with the module itself, its area, and what is in the area.

use ke_formats::area::{Are, Git};
use ke_formats::gff::{Gff, Struct};
use ke_formats::ifo::Ifo;
use ke_formats::{Archive, ReadError, ResId, ResRef, ResType, Rgb};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_script::{Machine, Text};

use super::numbers::Numbers;
use super::{action, state};
use crate::ai::Noticed;
use crate::animation::{self, Animation};
use crate::content::Content;
use crate::effect;
use crate::module::{Saved, Visited, pack};
use crate::object::{Object, by_rules};
use crate::output::Output;
use crate::script::Ctx;
use crate::world::World;

/// The lists of objects in the file of an area.
const LISTS: [&str; 10] = [
    "Creature List",
    "List",
    "Door List",
    "TriggerList",
    "Encounter List",
    "WaypointList",
    "SoundList",
    "Placeable List",
    "StoreList",
    "AreaEffectList",
];

/// A module as a save has it.
#[derive(Debug)]
pub(super) struct SavedModule {
    pub(super) name: ResRef,
    /// The whole archive.
    pub(super) archive: Vec<u8>,
    pub(super) information: Struct,
    /// The file of the area's header.
    pub(super) header: Vec<u8>,
    pub(super) objects: Struct,
}

impl SavedModule {
    /// Reads the files in the archive of a module. One that is missing is empty.
    pub(super) fn read(name: ResRef, archive: Vec<u8>) -> Result<Self, ReadError> {
        let files = Archive::from_bytes(format!("{name}.sav"), archive.clone())?;
        let file = |name: ResRef, kind: ResType| {
            let entry = files.find(ResId::new(name, kind));
            entry.map(|entry| files.read(entry)).transpose()
        };
        let gff = |name: ResRef, kind: ResType| -> Result<Struct, ReadError> {
            let Some(bytes) = file(name, kind)? else { return Ok(Struct::default()) };
            super::parse(files.path().join(ResId::new(name, kind).to_string()), &bytes)
        };
        let information = gff(ResRef::new("module").unwrap_or_default(), ResType::IFO)?;
        let area = information.list("Mod_Area_list").first().and_then(|area| area.resref("Area_Name"));
        let area = area.unwrap_or(name);
        let header = file(area, ResType::ARE)?.unwrap_or_default();
        Ok(Self { name, header, objects: gff(area, ResType::GIT)?, information, archive })
    }

    /// How many numbers its objects have used up.
    pub(super) fn count(&self) -> u32 {
        // The module and the area have the first two, whatever a damaged file says.
        self.information.u32("Mod_NextObjId0").unwrap_or_default().clamp(2, ObjectId::INVALID.raw() / 1000)
    }

    /// Makes the module as the party left it, for the time when it comes back. It needs only what all modules share.
    /// `free` is a number from which on nobody has one, before and after.
    pub(super) fn unpack(&self, content: &Content, numbers: &mut Numbers, free: &mut ObjectId) -> Option<Visited> {
        let page = content.code_page();
        let header = Gff::read(&self.header).map(|header| header.root).unwrap_or_default();
        let saved = Saved {
            information: Ifo::read(&self.information, page),
            header: Are::read(&header, page),
            objects: Git::read(&self.objects, page),
        };
        let mut world = World::new(0);
        world.objects.keep_free(*free);
        saved.make(&mut world, content, numbers).ok()?;
        *free = world.objects.next_number();
        // Everybody has had his things for long, so nothing is to be heard of them (K1 0x00500350).
        world.events.clear();
        let numbers = &*numbers;
        for from in LISTS.iter().flat_map(|list| self.objects.list(list)) {
            if let Some(number) = from.u32("ObjectId") {
                give_state(&mut world, numbers.find(ObjectId::new(number)), from, content, numbers);
            }
        }
        for (id, from) in [(world.module.object, &self.information), (world.area.object, &self.objects)] {
            if let Some(object) = world.objects.get_mut(id) {
                object.locals = state::read_variables(from);
            }
        }
        let properties = &saved.objects.properties;
        world.area.restricted = properties.restrict_mode.unwrap_or(saved.header.restrict_mode);
        world.area.unescapable = properties.unescapable.unwrap_or(saved.header.unescapable);
        let transit = self.objects.structure("AreaProperties").and_then(|settings| settings.u8("DisableTransit"));
        world.area.is_transit_off = transit.map_or(saved.header.disable_transit, |flag| flag != 0);
        world.area.last_crossing = properties.transition_next.unwrap_or_default();
        let is_new = |color: &Rgb| *color != saved.header.light.sun.fog_color;
        world.area.sky.fog_color = properties.fog_color.filter(is_new).map(|Rgb(color)| {
            let [red, green, blue] = color.map(|part| f32::from(part) / 255.0);
            Vec3::new(red, green, blue)
        });
        let tokens = saved.information.tokens.iter();
        world.dialogue.tokens = tokens.map(|token| (token.number as i32, content.encode(&token.value))).collect();
        for event in state::read_events(&self.information, content, &world.clock, numbers) {
            world.events.post(event);
        }
        Some(pack(&mut world))
    }
}

/// What a save says about an object beyond its template (K1 0x004d1cf0, 0x00500350).
pub(super) fn give_state(world: &mut World, id: ObjectId, from: &Struct, content: &Content, numbers: &Numbers) {
    let effects = from.list("EffectList");
    if !effects.is_empty() {
        // What comes of it for eyes and ears was over long ago.
        let (mut output, mut machine) = (Output::default(), Machine::new(content.game()));
        let mut ctx = Ctx::new(world, content, &mut output, &mut machine);
        effects.iter().for_each(|effect| effect::restore(&mut ctx, id, state::read_effect(effect, numbers)));
    }
    let most = by_rules(world, content, id, |creature| (creature.max_hit_points(), creature.max_force_points()));
    let clock = world.clock.clone();
    let Some(object) = world.objects.get_mut(id) else { return };
    let flag = |label: &str, without: bool| from.u8(label).map_or(without, |flag| flag != 0);
    let other = |label: &str| numbers.find(from.u32(label).map_or(ObjectId::INVALID, ObjectId::new));
    object.locals = state::read_variables(from);
    object.commandable = flag("Commandable", true);
    object.tasks = action::read(from, content, numbers);
    if let Some(placeable) = object.placeable_mut()
        && let Some(pose) = from.i32("Animation").and_then(|number| animation::pose(Animation(number as u16)))
    {
        placeable.pose = pose;
    }
    if object.encounter().is_some() {
        (object.last.entering, object.last.exiting) = (other("LastEntered"), other("LastLeft"));
    }
    if let Some(encounter) = object.encounter_mut() {
        encounter.started = flag("Started", false);
        encounter.alive = from.i32("NumberSpawned").unwrap_or_default();
        encounter.resets = from.i32("CurrentSpawns").unwrap_or_default();
        let waiting = from.list("SpawnList").iter();
        encounter.waiting = waiting.filter_map(|entry| entry.resref("SpawnResRef")).collect();
        // It has a time also before anything has happened.
        let ended = clock.moment(["LastSpawnDay", "LastSpawnTime"].map(|label| from.u32(label).unwrap_or_default()));
        let is_waiting = !encounter.active && !encounter.started && encounter.reset_after.is_some();
        encounter.ended = is_waiting.then_some(ended);
    }
    if object.creature().is_some() {
        give_creature_state(object, from, numbers, most);
    }
    for item in ["Equip_ItemList", "ItemList"].iter().flat_map(|list| from.list(list)) {
        let id = numbers.find(item.u32("ObjectId").map_or(ObjectId::INVALID, ObjectId::new));
        if let Some(item_here) = world.objects.get_mut(id).and_then(Object::item_mut) {
            // Whoever gets something finds it new, but this was there before.
            item_here.is_new = item.u8("NewItem").is_some_and(|flag| flag != 0);
        }
    }
}

fn give_creature_state(object: &mut Object, from: &Struct, numbers: &Numbers, most: Option<(i32, i32)>) {
    let flag = |label: &str, without: bool| from.u8(label).map_or(without, |flag| flag != 0);
    object.remains.destroyable = flag("IsDestroyable", true);
    object.remains.raiseable = flag("IsRaiseable", true);
    object.remains.selectable = flag("DeadSelectable", true);
    object.ears.open = flag("Listening", false);
    for pattern in from.list("ExpressionList") {
        let text = Text::new(pattern.string("ExpressionString").unwrap_or_default());
        object.ears.listen_for(text, pattern.i32("ExpressionId").unwrap_or_default());
    }
    if let Some((most_hits, _)) = most {
        object.max_hit_points = most_hits;
        object.hit_points = points(from, ["HitPoints", "CurrentHitPoints"], most_hits);
    }
    object.remains.is_lying = object.hit_points < 1;
    let Some(creature) = object.creature_mut() else { return };
    if let Some((_, most_force)) = most {
        creature.force_points = points(from, ["ForcePoints", "CurrentForce"], most_force);
    }
    creature.membership.brought_experience = from.i32("JoiningXP").unwrap_or_default() as u32;
    creature.routine.spawned = flag("CreatnScrptFird", false);
    for noticed in from.list("PerceptionList") {
        let (Some(number), Some(how)) = (noticed.u32("ObjectId"), noticed.u8("PerceptionData")) else { continue };
        let other = numbers.find(ObjectId::new(number));
        if other.is_valid() {
            creature.routine.senses.remember(Noticed { creature: other, seen: how & 1 != 0, heard: how & 2 != 0 });
        }
    }
}

/// The hit points or Force points that a creature has now. A save counts them without what abilities, feats and items add to
/// the most that it can have (K1 0x005b1b90).
fn points(from: &Struct, [whole, now]: [&str; 2], most: i32) -> i32 {
    let [whole, now] = [whole, now].map(|label| i32::from(from.i16(label).unwrap_or_default()));
    most + now - whole
}
