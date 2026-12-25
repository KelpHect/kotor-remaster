//! A module in the form of the original's saves: an archive with the module, its area, and what is in the area.

use ke_formats::area::Are;
use ke_formats::gff::{Gff, Label, Struct, Value};
use ke_formats::{ArchiveKind, ArchiveWriter, ErfStamp, ResRef, ResType, StoredName};
use ke_frame::ObjectId;
use ke_script::Text;

use super::draft::{Base, Draft};
use super::layout;
use super::objects::{Find, LISTS, Scribe, is_saved};
use crate::content::Content;
use crate::map;
use crate::object::{Hook, Object};
use crate::save::numbers::Numbers;
use crate::save::state;
use crate::world::World;

/// The fields for the scripts of the module. Saves have none for putting on items.
const SCRIPTS: [(&str, Hook); 14] = [
    ("Mod_OnHeartbeat", Hook::Heartbeat),
    ("Mod_OnUsrDefined", Hook::UserDefined),
    ("Mod_OnClientEntr", Hook::PlayerEnter),
    ("Mod_OnClientLeav", Hook::PlayerLeave),
    ("Mod_OnActvtItem", Hook::ActivateItem),
    ("Mod_OnAcquirItem", Hook::AcquireItem),
    ("Mod_OnUnAqreItem", Hook::LoseItem),
    ("Mod_OnModLoad", Hook::ModuleLoad),
    ("Mod_OnModStart", Hook::ModuleStart),
    ("Mod_OnPlrDeath", Hook::PlayerDeath),
    ("Mod_OnPlrDying", Hook::PlayerDying),
    ("Mod_OnSpawnBtnDn", Hook::SpawnButton),
    ("Mod_OnPlrRest", Hook::PlayerRest),
    ("Mod_OnPlrLvlUp", Hook::PlayerLevelUp),
];

/// The number of the outermost struct of a file.
pub(super) const ROOT: u32 = u32::MAX;

/// What a module is written from.
pub(super) struct Scene<'a> {
    /// A world in which the module is open.
    pub world: &'a World,
    pub content: &'a Content,
    pub numbers: &'a Numbers,
    /// The files from which the module was opened: the module, its area, and the header of that.
    pub module: &'a Struct,
    pub area: &'a Struct,
    pub header: &'a [u8],
    pub find: Find<'a>,
    /// The player's character, and the number that it gets on the next visit.
    pub player: &'a Object,
    pub next_player: ObjectId,
    /// What is known about the character that this engine doesn't know.
    pub known_player: Base<'a>,
}

impl Scene<'_> {
    /// The archive (K1 0x004b2e70).
    pub(super) fn write(&self, stamp: ErfStamp) -> Vec<u8> {
        let mut scribe = Scribe::new(self.world, self.content, self.numbers, self.find, [self.module, self.area]);
        let name = self.world.area.name;
        let mut archive = ArchiveWriter::new();
        let area = Gff::new(*b"GIT ", self.area_file(&mut scribe)).write();
        archive.add(name, ResType::GIT, &area);
        archive.add(name, ResType::ARE, self.header);
        let module = Gff::new(*b"IFO ", self.module_file(&mut scribe)).write();
        archive.add(StoredName::new("Module").unwrap_or_default(), ResType::IFO, &module);
        archive.into_erf(ArchiveKind::Mod, stamp)
    }

    fn base<'b>(&self, file: &'b Struct) -> Base<'b> {
        if is_saved(self.module) { Base::Saved(file) } else { Base::Template(file) }
    }

    /// Everything in the area (K1 0x0050ba00). A new area takes some of its settings from its header.
    fn area_file(&self, scribe: &mut Scribe<'_>) -> Struct {
        let (world, game) = (self.world, self.content.game());
        let mut lists = scribe.area();
        let mut draft = Draft::new(game, &[layout::AREA], self.base(self.area));
        if let Some(area) = world.objects.get(world.area.object) {
            draft.structure("SWVarTable", state::write_variables(&area.locals, game));
        }
        for list in LISTS {
            draft.list(list, lists.remove(list).unwrap_or_default());
        }
        let mut known = Gff::read(self.header).map(|header| header.root).unwrap_or_default();
        if let Some(Value::Struct(properties)) = draft.get("AreaProperties") {
            properties.fields.iter().for_each(|field| known.set(&field.label.to_string(), field.value.clone()));
        }
        let mut properties = Draft::new(game, &[layout::AREA_PROPERTIES], Base::Template(&known));
        properties.int("RestrictMode", world.area.restricted);
        properties.int("Unescapable", world.area.unescapable);
        properties.int("DisableTransit", world.area.is_transit_off);
        let reward = world.area.reward;
        properties.int("StealthXPEnabled", reward.is_open);
        for (label, amount) in
            [("StealthXPMax", reward.most), ("StealthXPCurrent", reward.left), ("StealthXPLoss", reward.loss)]
        {
            properties.int(label, amount);
        }
        let (music, background) = (&world.area.music, &world.area.background);
        for (label, number) in [
            ("MusicDelay", music.delay_ms),
            ("MusicDay", music.day),
            ("MusicNight", music.night),
            ("MusicBattle", music.battle),
            ("AmbientSndDay", background.day),
            ("AmbientSndNight", background.night),
            ("AmbientSndDayVol", background.day_volume.into()),
            ("AmbientSndNitVol", background.night_volume.into()),
        ] {
            properties.int(label, number);
        }
        if let Some(color) = world.area.sky.fog_color {
            let [red, green, blue] = color.to_array().map(|part| (part * 255.0) as u8);
            properties.int("SunFogColor", u32::from_le_bytes([red, green, blue, 0]));
        }
        draft.int("TransPendNextID", world.area.last_crossing);
        properties.int("TransPendNextID", world.area.last_crossing);
        draft.structure("AreaProperties", properties.finish(100));
        if !world.area.explored.corners.is_empty() {
            draft.structure("AreaMap", self.map());
        }
        let cameras = match draft.get("CameraList") {
            Some(Value::List(cameras)) => cameras
                .iter()
                .map(|camera| Draft::new(game, &[layout::CAMERA], Base::Template(camera)).finish(14))
                .collect(),
            _ => Vec::new(),
        };
        draft.list("CameraList", cameras);
        draft.finish(ROOT)
    }

    /// What the party has seen of the map.
    fn map(&self) -> Struct {
        let header = Gff::read(self.header).map(|header| header.root).unwrap_or_default();
        let columns = Are::read(&header, self.content.code_page()).map.map_or(0, |map| map.columns);
        let [columns, rows] = map::cells(self.content.game(), columns);
        let corners = self.world.area.explored.corners.iter();
        let seen: Vec<u8> = corners.flat_map(|corners| corners.to_le_bytes()).collect();
        let mut map = Draft::new(self.content.game(), &[layout::AREA_MAP], Base::Nothing);
        map.int("AreaMapResX", columns);
        map.int("AreaMapResY", rows);
        map.int("AreaMapDataSize", seen.len() as i64);
        map.bytes("AreaMapData", seen);
        map.finish(101)
    }

    /// The module, its clock, what waits for its time, and the player (K1 0x004c7050, 0x004c7870).
    fn module_file(&self, scribe: &mut Scribe<'_>) -> Struct {
        let (world, game) = (self.world, self.content.game());
        let number = |id: ObjectId| self.numbers.in_file(id).raw();
        let mut draft = Draft::new(game, &[layout::MODULE], self.base(self.module));
        draft.int("Mod_IsSaveGame", 1);
        draft.int("Mod_Effect_NxtId", world.effects.next_name() as i64);
        draft.int("Mod_NextCharId0", self.next_player.raw());
        draft.int("Mod_NextCharId1", i32::MAX);
        draft.int("Mod_NextObjId0", number(world.objects.next_number()));
        let [day, time] = world.clock.day_and_time(world.clock.now());
        draft.int("Mod_StartYear", day / 336);
        draft.int("Mod_StartMonth", day / 28 % 12 + 1);
        draft.int("Mod_StartDay", day % 28 + 1);
        let clock = world.clock.time_of_day();
        draft.int("Mod_StartHour", clock.hour);
        draft.int("Mod_StartMinute", clock.minute);
        draft.int("Mod_StartSecond", clock.second);
        draft.int("Mod_StartMiliSec", clock.millisecond);
        draft.int("Mod_PauseDay", day);
        draft.int("Mod_PauseTime", time);
        if let Some(module) = world.objects.get(world.module.object) {
            draft.text("Mod_Tag", module.tag().as_bytes());
            for (label, hook) in SCRIPTS {
                draft.name(label, module.hooks.get(hook).unwrap_or_default());
            }
            draft.structure("SWVarTable", state::write_variables(&module.locals, game));
        }
        let mut area = match draft.get("Mod_Area_list") {
            Some(Value::List(areas)) => areas.first().cloned().unwrap_or_default(),
            _ => Struct::default(),
        };
        area.id = 6;
        area.fields.retain(|field| field.label == Label::new("Area_Name"));
        if area.fields.is_empty() {
            area.set("Area_Name", Value::ResRef(world.area.name.as_str().into()));
        }
        area.set("ObjectId", Value::U32(number(world.area.object)));
        draft.list("Mod_Area_list", vec![area]);
        let token = |(number, words): (&i32, &Text)| {
            let mut token = Struct::new(7);
            token.set("Mod_TokensNumber", Value::U32(*number as u32));
            token.set("Mod_TokensValue", Value::String(words.as_bytes().to_vec()));
            token
        };
        draft.list("Mod_Tokens", world.dialogue.tokens.iter().map(token).collect());
        draft.list("EventQueue", state::write_events(world, self.numbers));
        draft.list("Mod_PlayerList", scribe.player(self.player, self.known_player).into_iter().collect());
        draft.finish(ROOT)
    }
}

/// The name of the area in the file of a module.
pub(super) fn area_name(module: &Struct) -> Option<ResRef> {
    module.list("Mod_Area_list").first()?.resref("Area_Name")
}
