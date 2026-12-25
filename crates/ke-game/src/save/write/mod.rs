//! Writing a world as a save of the original.
//!
//! `layout.rs` says which fields the structs in a save have, in which order and of which type. `draft.rs` fills them in:
//! what the world knows comes first, then what the save or the template says from which something came, then what the
//! original gives a new object. So a field that nobody here knows survives, and none is ever missing.

mod draft;
mod layout;
mod modules;
mod objects;
mod party;

use std::collections::BTreeMap;

use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{ArchiveKind, ArchiveWriter, ErfStamp, Install, ResId, ResRef, ResType};
use ke_frame::ObjectId;

use super::header::Header;
use super::modules::SavedModule;
use super::numbers::Numbers;
use super::{LoadError, OriginalSave};
use crate::content::Content;
use crate::object::Object;
use crate::party::Stored;
use crate::world::World;
use draft::Base;
pub(super) use draft::list_of;
use modules::Scene;
use objects::Scribe;

/// Everything from which a save of the original is written.
pub struct Export<'a> {
    /// The world.
    pub world: &'a World,
    /// The content of its module.
    pub content: &'a Content,
    /// The game, for the files of the other modules.
    pub install: &'a Install,
    /// The save from which the campaign went on, if it was one of the original. What hasn't changed since is taken over
    /// byte by byte, and what this engine doesn't know isn't lost.
    pub source: Option<&'a OriginalSave>,
    /// What the list of saves shows.
    pub header: &'a Header,
    /// The picture: a TGA file of 256 by 256 pixels.
    pub picture: &'a [u8],
    /// The date for the archives: years since 1900, and days since the first of January.
    pub date: [u32; 2],
}

/// The number of the player's character on the first visit of a module (K1 0x004d80e0).
const FIRST_PLAYER: u32 = 0x7fff_ffff;

impl Export<'_> {
    /// The files of the save by their names.
    ///
    /// # Errors
    ///
    /// Fails when the files of a module can't be read, or when the source makes no sense.
    pub fn files(&self) -> Result<BTreeMap<&'static str, Vec<u8>>, LoadError> {
        let (world, content) = (self.world, self.content);
        let stamp = ErfStamp { year: self.date[0], day: self.date[1], description: 0 };
        // What the source looked like as a world. A module that is still the same wasn't touched.
        let before = self.source.map(|source| source.unpack(content)).transpose()?;
        let known = |name: ResRef| {
            let (source, before) = (self.source?, before.as_ref()?);
            Some((source.modules.iter().find(|module| module.name == name)?, before.numbers.get(&name)?))
        };
        let mut entries: BTreeMap<ResId, Vec<u8>> = BTreeMap::new();
        if let Some(source) = self.source {
            entries.extend(source.others.iter().cloned());
        }
        for (name, visited) in world.visits.modules.iter().filter(|(name, _)| **name != world.module.name) {
            let same = before.as_ref().and_then(|before| before.world.visits.modules.get(name));
            let archive = match known(*name) {
                Some((known, _)) if same == Some(visited) => known.archive.clone(),
                known => {
                    let mut scene = visited.alone();
                    scene.objects.keep_free(world.objects.next_number());
                    (scene.clock, scene.party.player) = (world.clock.clone(), world.party.player);
                    scene.effects = world.effects.clone();
                    self.module(*name, scene, known, stamp)?
                }
            };
            entries.insert(ResId::new(*name, ResType::SAV), archive);
        }
        let archive = self.module(world.module.name, world.clone(), known(world.module.name), stamp)?;
        entries.insert(ResId::new(world.module.name, ResType::SAV), archive);

        let id = |name: &str, kind| ResId::new(ResRef::new(name).unwrap_or_default(), kind);
        let numbers = known(world.module.name).map(|(_, numbers)| numbers.clone());
        let numbers = numbers.unwrap_or_else(|| Numbers::new(world.module.object, 1, None));
        for (number, companion) in world.party.companions.iter().enumerate() {
            let before = before.as_ref().map(|before| &before.world.party.companions[number].stored);
            let known = self.source.and_then(|source| {
                let known = source.companions.iter().find(|(companion, _)| *companion == number);
                known.map(|(_, file)| file)
            });
            let file = match &companion.stored {
                // Whoever is in the world is written as it is now (K1 0x005665c0).
                _ if world.objects.contains(companion.object) => {
                    self.somebody(world, &numbers, companion.object, saved(known))
                }
                stored if before == Some(stored) => continue,
                Some(stored) => self.somebody_away(stored, saved(known)),
                None => continue,
            };
            entries.insert(id(&format!("availnpc{number}"), ResType::UTC), file);
        }
        if let Some(own) = world
            .party
            .own
            .as_ref()
            .filter(|own| before.as_ref().is_none_or(|before| before.world.party.own.as_ref() != Some(own)))
        {
            let file = self.somebody_away(own, saved(self.source.and_then(|source| source.own.as_ref())));
            entries.insert(id("pc", ResType::UTC), file);
        }
        let mut inventory = Struct::new(modules::ROOT);
        inventory.set("ItemList", Value::List(objects::supplies(world, content)));
        entries.insert(id("inventory", ResType::RES), Gff::new(*b"INV ", inventory).write());
        let factions = self.source.and_then(|source| source.factions.as_ref());
        let factions = party::factions(&world.factions, content, factions);
        entries.insert(id("repute", ResType::FAC), Gff::new(*b"FAC ", factions).write());

        // The original adds the files in the order of a folder, by their names.
        let mut archive = ArchiveWriter::new();
        entries.iter().for_each(|(id, bytes)| archive.add(id.name, id.kind, bytes));
        let party = party::party_table(world, content, saved(self.source.map(|source| &source.party)));
        let globals = party::globals(world, content, self.source.map(|source| &source.globals));
        Ok(BTreeMap::from([
            ("GLOBALVARS.res", Gff::new(*b"GVT ", globals).write()),
            ("PARTYTABLE.res", Gff::new(*b"PT  ", party).write()),
            ("SAVEGAME.sav", archive.into_erf(ArchiveKind::Mod, stamp)),
            ("savenfo.res", Gff::new(*b"NFO ", party::information(world, content, self.header)).write()),
            ("Screen.tga", self.picture.to_vec()),
        ]))
    }

    /// The file of a creature that is in a world.
    fn somebody(&self, world: &World, numbers: &Numbers, id: ObjectId, known: Base<'_>) -> Vec<u8> {
        let nothing = Struct::default();
        let mut scribe = Scribe::new(world, self.content, numbers, &|_| None, [&nothing, &nothing]);
        Gff::new(*b"UTC ", scribe.creature_file(id, known).unwrap_or_default()).write()
    }

    /// The file of somebody who is in no world.
    fn somebody_away(&self, stored: &Stored, known: Base<'_>) -> Vec<u8> {
        let mut world = World::new(0);
        world.objects.put_back(Object::clone(&stored.creature));
        stored.items.iter().for_each(|item| world.objects.put_back(item.clone()));
        self.somebody(&world, &Numbers::new(ObjectId::INVALID, 0, None), stored.creature.id(), known)
    }

    /// The archive of a module that is open in `world`. Of one from the source its structs and numbers are known.
    fn module(
        &self,
        name: ResRef,
        mut world: World,
        known: Option<(&SavedModule, &Numbers)>,
        stamp: ErfStamp,
    ) -> Result<Vec<u8>, LoadError> {
        let mut resources = self.install.resources().clone();
        resources.mount_module(name, None)?;
        let find = |id: ResId| Gff::read(&resources.read(id).ok()?).ok().map(|file| file.root);
        let new;
        let (module, area, header) = if let Some((known, _)) = known {
            (&known.information, &known.objects, known.header.as_slice())
        } else {
            let module = find(ResId::new(ResRef::new("module").unwrap_or_default(), ResType::IFO)).unwrap_or_default();
            let area = modules::area_name(&module).unwrap_or(name);
            let objects = find(ResId::new(area, ResType::GIT)).unwrap_or_default();
            new = (module, objects, resources.read(ResId::new(area, ResType::ARE))?);
            (&new.0, &new.1, new.2.as_slice())
        };
        world.clock.set_minutes_per_hour(module.u8("Mod_MinPerHour").unwrap_or_default());

        let player = self.world.objects.get(self.world.party.player).ok_or(LoadError::Lacks("player"))?;
        // Every visit gives the player's character another number, one less each time.
        let next = ObjectId::new(module.u32("Mod_NextCharId0").filter(|_| known.is_some()).unwrap_or(FIRST_PLAYER));
        let same_visit =
            known.and_then(|(_, numbers)| numbers.player_in_file()).filter(|_| name == self.world.module.name);
        let (number, next) = same_visit.map_or((next, ObjectId::new(next.raw() - 1)), |number| (number, next));
        let numbers = known.map_or_else(|| Numbers::new(world.module.object, 1, None), |(_, numbers)| numbers.clone());
        let numbers = numbers.with_player(number, player.id());
        let scene = Scene {
            world: &world,
            content: self.content,
            numbers: &numbers,
            module,
            area,
            header,
            find: &find,
            player,
            next_player: next,
            known_player: saved(self.source.and_then(OriginalSave::player)),
        };
        Ok(scene.write(stamp))
    }
}

fn saved(file: Option<&Struct>) -> Base<'_> {
    file.map_or(Base::Nothing, Base::Saved)
}
