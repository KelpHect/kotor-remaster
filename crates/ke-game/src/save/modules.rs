//! The modules in a save: each is an archive with the module itself, its area, and what is in the area.

use ke_formats::area::{Are, Git};
use ke_formats::gff::Struct;
use ke_formats::ifo::Ifo;
use ke_formats::{Archive, ReadError, ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_script::Text;

use super::numbers::Numbers;
use super::state;
use crate::ai::Noticed;
use crate::content::Content;
use crate::module::{Saved, Visited, pack};
use crate::object::by_rules;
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
pub(super) struct SavedModule {
    pub(super) name: ResRef,
    pub(super) information: Struct,
    header: Struct,
    objects: Struct,
}

impl SavedModule {
    /// Reads the files in the archive of a module. One that is missing is empty.
    pub(super) fn read(name: ResRef, archive: &Archive) -> Result<Self, ReadError> {
        let file = |name: ResRef, kind: ResType| -> Result<Struct, ReadError> {
            let Some(entry) = archive.find(ResId::new(name, kind)) else { return Ok(Struct::default()) };
            super::parse(archive.path().join(entry.id.to_string()), &archive.read(entry)?)
        };
        let information = file(ResRef::new("module").unwrap_or_default(), ResType::IFO)?;
        let area = information.list("Mod_Area_list").first().and_then(|area| area.resref("Area_Name"));
        let area = area.unwrap_or(name);
        Ok(Self { name, header: file(area, ResType::ARE)?, objects: file(area, ResType::GIT)?, information })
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
        let saved = Saved {
            information: Ifo::read(&self.information, page),
            header: Are::read(&self.header, page),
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
        let setting = |label: &str| {
            let properties = self.objects.structure("AreaProperties")?;
            properties.u8(label).map(|flag| flag != 0)
        };
        world.area.restricted = setting("RestrictMode").unwrap_or(saved.header.restrict_mode);
        world.area.unescapable = setting("Unescapable").unwrap_or(saved.header.unescapable);
        for event in state::read_events(&self.information, content, &world.clock, numbers) {
            world.events.post(event);
        }
        Some(pack(&mut world))
    }
}

/// What a save says about an object beyond its template (K1 0x004d1cf0, 0x00500350).
pub(super) fn give_state(world: &mut World, id: ObjectId, from: &Struct, content: &Content, numbers: &Numbers) {
    let most = by_rules(world, content, id, |creature| (creature.max_hit_points(), creature.max_force_points()));
    let Some(object) = world.objects.get_mut(id) else { return };
    let flag = |label: &str, without: bool| from.u8(label).map_or(without, |flag| flag != 0);
    object.locals = state::read_variables(from);
    object.commandable = flag("Commandable", true);
    object.tasks = state::read_tasks(from, content, numbers);
    if object.creature().is_none() {
        return;
    }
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
