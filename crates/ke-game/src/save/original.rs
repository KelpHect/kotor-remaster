use std::fs;
use std::path::Path;
use std::sync::Arc;

use ke_formats::gff::Struct;
use ke_formats::ifo::ModuleTime;
use ke_formats::objects::Utc;
use ke_formats::save::{AutosaveInfo, GlobalVars, Inventory, PartyTable, SaveInfo};
use ke_formats::{Archive, CodePage, Fac, ReadError, ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::BaseItemId;
use ke_script::{Location, Text};

use super::modules::{SavedModule, give_state};
use super::numbers::Numbers;
use super::{LoadError, parse};
use crate::area::Destination;
use crate::content::Content;
use crate::faction::Factions;
use crate::globals::Global;
use crate::item::{self, Furnish, Purse};
use crate::module;
use crate::object::template;
use crate::world::World;

/// A saved game of the original, K1 or K2.
///
/// The world needs the content of the module to which the save belongs, so there are two steps: read the files, then ask
/// for the [module](Self::module) and make the [world](Self::world).
pub struct OriginalSave {
    information: SaveInfo,
    /// Where the party is, or where it goes in an automatic save.
    module: ResRef,
    party: Struct,
    globals: Struct,
    factions: Option<Struct>,
    inventory: Option<Struct>,
    modules: Vec<SavedModule>,
    /// The player's character on the way to the module. Only automatic saves have it.
    traveller: Option<Struct>,
}

impl OriginalSave {
    /// Reads the files in the folder of a save.
    ///
    /// # Errors
    ///
    /// Fails when a file is missing or damaged, or when the save doesn't say to which module it belongs.
    pub fn read(folder: &Path) -> Result<Self, LoadError> {
        Self::from_files(|name| {
            let path = folder.join(name);
            fs::read(&path).map_err(|cause| ReadError::File { path, cause })
        })
    }

    /// Reads a save whose files `bytes` gives by their names.
    ///
    /// # Errors
    ///
    /// Fails like [`Self::read`].
    pub fn from_files(bytes: impl Fn(&str) -> Result<Vec<u8>, ReadError>) -> Result<Self, LoadError> {
        let file = |name: &str| parse(name.into(), &bytes(name)?);
        // Its texts are only for the list of saves.
        let information = SaveInfo::read(&file("savenfo.res")?, CodePage::Western);
        let module = ResRef::new(&information.last_module).filter(|module| !module.is_empty());
        let module = module.ok_or(LoadError::Lacks("module"))?;
        let traveller = if information.is_autosave { Some(file("pifo.ifo")?) } else { None };

        let archive = Archive::from_bytes("SAVEGAME.sav", bytes("SAVEGAME.sav")?)?;
        let mut modules = Vec::new();
        for entry in archive.entries().iter().filter(|entry| entry.id.kind == ResType::SAV) {
            modules.push(SavedModule::read(entry.id.name, &archive.open_inner(entry)?)?);
        }
        let inside = |name: &str, kind: ResType| -> Result<Option<Struct>, ReadError> {
            let entry = archive.find(ResId::new(ResRef::new(name).unwrap_or_default(), kind));
            entry.map(|entry| parse(archive.path().join(entry.id.to_string()), &archive.read(entry)?)).transpose()
        };
        let (factions, inventory) = (inside("repute", ResType::FAC)?, inside("inventory", ResType::RES)?);
        let (party, globals) = (file("PARTYTABLE.res")?, file("GLOBALVARS.res")?);
        Ok(Self { information, module, party, globals, factions, inventory, modules, traveller })
    }

    /// The module in which the party is, or to which it goes in an automatic save.
    pub fn module(&self) -> ResRef {
        self.module
    }

    /// Makes the world. `content` is that of the [module](Self::module), as if the party had never been there.
    ///
    /// The party arrives within the first steps, at the place where it was.
    ///
    /// # Errors
    ///
    /// Fails when the player's character makes no sense or the module can't be opened.
    pub fn world(&self, content: &Content) -> Result<World, LoadError> {
        let mut world = World::new(self.information.time_played);
        module::begin(&mut world, content);
        world.campaign.go_on(self.information.time_played, self.information.cheat_used);
        self.read_globals(&mut world, content);
        if let Some(factions) = &self.factions {
            world.factions = Factions::from_save(&Fac::read(factions, content.code_page()));
            world.visits.keep_factions(world.factions.clone());
        }

        // The player's character is in the module where the save was made, or on the way in an automatic save. What
        // others know of it counts only there.
        let here = self.modules.iter().find(|module| module.name == self.module);
        let information = self.traveller.as_ref().or(here.map(|module| &module.information));
        let player = information.and_then(|information| information.list("Mod_PlayerList").first());
        let player = player.ok_or(LoadError::Lacks("player"))?;
        let mut form = Utc::read(player, content.code_page());
        // A companion who is played instead has no levels of its own (K1 0x005b1b90).
        form.is_player &= self.party.i32("PT_CONTROLLED_NPC").is_none_or(|companion| companion == -1);
        let id = add_player(&mut world, content, &form)?;
        if self.traveller.is_some() {
            form.furnish(&mut world, content, id);
        }
        for module in &self.modules {
            let is_here = self.traveller.is_none() && module.name == self.module;
            let number = player.u32("ObjectId").filter(|_| is_here).map(ObjectId::new);
            let first = world.objects.next_number();
            let mut numbers = Numbers::new(first, module.count(), number.map(|number| (number, id)));
            world.objects.keep_free(ObjectId::new(first.raw() + module.count()));
            if is_here {
                let first_item = world.objects.next_number();
                form.furnish(&mut world, content, id);
                numbers.note_items(first_item, &form.numbers());
            }
            let mut free = world.objects.next_number();
            if let Some(visited) = module.unpack(content, &mut numbers, &mut free) {
                world.visits.modules.insert(module.name, Arc::new(visited));
            }
            world.objects.keep_free(free);
            if is_here {
                give_state(&mut world, id, player, content, &numbers);
            }
        }

        self.read_supplies(&mut world, content);

        let mut destination = Destination::entry(self.module);
        if let Some(journey) = &self.information.autosave {
            destination.waypoint = Text::new(journey.start_waypoint.as_bytes());
        }
        module::open(&mut world, content, &destination)?;
        self.set_clock(&mut world, content, here);
        if self.traveller.is_none() {
            world.campaign.is_loaded = true;
            world.module.entry = vector(player, ["XPosition", "YPosition", "ZPosition"]);
            world.module.entry_direction = vector(player, ["XOrientation", "YOrientation", "ZOrientation"]);
        }
        Ok(world)
    }

    /// What the party has together (K1 0x00565d20, K2 0x005fbf60).
    fn read_supplies(&self, world: &mut World, content: &Content) {
        let party = PartyTable::read(&self.party, content.code_page());
        let supplies = &mut world.supplies;
        supplies.purse = Purse {
            credits: party.gold as i32,
            components: party.k2.components as i32,
            chemicals: party.k2.chemicals as i32,
        };
        supplies.cards.iter_mut().zip(&party.pazaak_cards).for_each(|(cards, count)| *cards = *count);
        let factors = (0..).map(BaseItemId).zip(party.cost_multipliers);
        supplies.price_factors = factors.filter(|(_, factor)| *factor != 1.0).collect();
        if let Some(inventory) = &self.inventory {
            item::supply(world, content, &Inventory::read(inventory, content.code_page()).items);
        }
    }

    /// The clock goes on where it was. An automatic save has the time in another file.
    fn set_clock(&self, world: &mut World, content: &Content, here: Option<&SavedModule>) {
        if let Some(AutosaveInfo { time_year, time_date: [month, day, hour], time, .. }) = &self.information.autosave {
            let [minute, second, millisecond] = time.map(u32::from);
            let date = [*time_year, (*month).into(), (*day).into()];
            world.clock.set(date, [(*hour).into(), minute, second, millisecond]);
        } else if let Some(here) = here {
            let time = ModuleTime::read(&here.information, content.code_page());
            let date = [time.year, time.month.into(), time.day.into()];
            world.clock.set(date, [time.hour.into(), time.minute.into(), time.second.into(), time.millisecond.into()]);
        }
    }

    /// The variables of the campaign. Names that the game doesn't declare are taken in as well (K1 0x0052a280).
    fn read_globals(&self, world: &mut World, content: &Content) {
        let globals = GlobalVars::read(&self.globals, content.code_page());
        for (name, value) in &globals.booleans {
            world.globals.declare(name, Global::Boolean(*value));
        }
        for (name, value) in &globals.numbers {
            world.globals.declare(name, Global::Number(*value as i8));
        }
        for (name, value) in &globals.strings {
            world.globals.declare(name, Global::String(content.encode(value)));
        }
        for (name, [position, orientation]) in &globals.locations {
            world.globals.declare(name, Global::Location(Location { position: *position, orientation: *orientation }));
        }
    }
}

/// Makes the player's character without what it has. Its scripts are those of the save.
fn add_player(world: &mut World, content: &Content, form: &Utc) -> Result<ObjectId, LoadError> {
    let character = template::creature(form, content, &mut world.random.turns);
    let character = character.ok_or(LoadError::Lacks("player who makes sense"))?;
    let hooks = character.hooks.clone();
    let id = module::add_player(world, character);
    if let Some(player) = world.objects.get_mut(id) {
        player.hooks = hooks;
    }
    Ok(id)
}

fn vector(from: &Struct, labels: [&str; 3]) -> Vec3 {
    Vec3::from(labels.map(|label| from.f32(label).unwrap_or_default()))
}
