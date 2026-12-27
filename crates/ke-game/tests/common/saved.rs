//! Saves of the original made in code, and those that the environment names.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use ke_formats::gff::{Gff, LocString, Struct, Value};
use ke_formats::{ArchiveKind, ArchiveWriter, ErfStamp, Game, ReadError, ResId, ResType};
use ke_game::Content;
use ke_game::save::{LoadError, OriginalSave};
use ke_script::Action;

use super::{Code, resref};

pub fn fields(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    fields.iter().for_each(|(label, value)| structure.set(label, value.clone()));
    structure
}

pub fn text(text: &str) -> Value {
    Value::String(text.into())
}

pub fn name(name: &str) -> Value {
    Value::ResRef(name.into())
}

pub fn list<const N: usize>(items: [Struct; N]) -> Value {
    Value::List(items.into())
}

/// An object with this number, at this x.
pub fn object(id: u32, number: u32, tag: &str, x: f32, more: &[(&str, Value)]) -> Struct {
    let first = [("ObjectId", Value::U32(number)), ("Tag", text(tag))];
    let place = ["XPosition", "X"].map(|label| (label, Value::F32(x)));
    let look = [("XOrientation", Value::F32(0.0)), ("YOrientation", Value::F32(1.0))];
    fields(id, &[&first[..], &place, &look, more].concat())
}

/// A piece of a script that prints a text and then the tag of `object`, which it has on its stack.
pub fn piece(id: u32, says: &str, object: u32) -> Value {
    // It copies the cell to give it away.
    let code = Code::new().string(says).call(Action::PrintString);
    let code = code.copy_top().call(Action::GetTag).call(Action::PrintString).end();
    let cell = fields(0, &[("Type", Value::I8(6)), ("Value", Value::U32(object))]);
    let stack = [("BasePointer", Value::I32(0)), ("StackPointer", Value::I32(1)), ("Stack", list([cell]))];
    Value::Struct(fields(
        id,
        &[
            ("Name", text("a_script")),
            ("CodeSize", Value::I32(code.bytes().len() as i32)),
            ("Code", Value::Binary(code.bytes().to_vec())),
            ("InstructionPtr", Value::I32(0)),
            ("Stack", Value::Struct(fields(0, &stack))),
        ],
    ))
}

/// The number of the player's character on its third visit of a module.
pub const PLAYER: u32 = 0x7fff_fffd;

/// The archive of a module with two creatures and a door. The guard has a task that takes a minute, one that prints, and one
/// that nobody knows. In half a minute somebody lets the door print.
pub fn module_archive(area: &str) -> Vec<u8> {
    let task = |id: u32, kind: u32, value: Value| {
        let parameter = fields(1, &[("Type", Value::U32(kind)), ("Value", value)]);
        fields(0, &[("ActionId", Value::U32(id)), ("NumParams", Value::U16(1)), ("Paramaters", list([parameter]))])
    };
    let tasks = [task(30, 2, Value::F32(60.0)), task(999, 1, Value::I32(1)), task(37, 5, piece(2, "then", 5))];
    let words = [1, 0, 1 << 31].map(|word| fields(0, &[("Variable", Value::U32(word))]));
    let bytes = [0, 200].map(|byte| fields(0, &[("Variable", Value::U8(byte))]));
    let table = fields(0, &[("BitArray", list(words)), ("ByteArray", list(bytes))]);
    let notices =
        |number: u32, how: u8| fields(0, &[("ObjectId", Value::U32(number)), ("PerceptionData", Value::U8(how))]);
    let guard = [
        ("HitPoints", Value::I16(20)),
        ("CurrentHitPoints", Value::I16(7)),
        ("CreatnScrptFird", Value::U8(1)),
        ("ScriptSpawn", name("spawn")),
        ("Commandable", Value::U8(0)),
        ("Listening", Value::U8(1)),
        ("ExpressionList", list([fields(5, &[("ExpressionId", Value::I32(9)), ("ExpressionString", text("help"))])])),
        ("PerceptionList", list([notices(3, 1), notices(PLAYER, 3), notices(PLAYER + 1, 3)])),
        ("SWVarTable", Value::Struct(table)),
        ("ActionList", list(tasks)),
        ("ItemList", list([object(0, 5, "blaster", 0.0, &[])])),
        ("OF_A_MOD", Value::I32(5)),
    ];
    let creatures = [object(4, 2, "Guard", 1.0, &guard), object(4, 3, "Cook", 2.0, &[("ScriptSpawn", name("spawn"))])];
    let door = object(8, 4, "Gate", 9.0, &[("OpenState", Value::U8(1)), ("HP", Value::I16(5))]);
    let settings = [("RestrictMode", Value::U8(1)), ("Unescapable", Value::U8(1))];
    let area_file = [
        ("Creature List", list(creatures)),
        ("Door List", list([door])),
        ("AreaProperties", Value::Struct(fields(100, &settings))),
        ("OF_A_MOD", Value::I32(5)),
    ];
    let event = fields(
        43_981,
        &[
            ("Day", Value::U32(0)),
            ("Time", Value::U32(3 * 120_000 + 30_000)),
            ("ObjectId", Value::U32(4)),
            ("CallerId", Value::U32(2)),
            ("EventId", Value::U32(1)),
            ("EventData", piece(30_583, "late", 2)),
        ],
    );
    let player =
        object(48_813, PLAYER, "", 5.0, &[("HitPoints", Value::I16(30)), ("CurrentHitPoints", Value::I16(12))]);
    let areas = list([fields(6, &[("Area_Name", name(area)), ("ObjectId", Value::U32(1))])]);
    let module = [
        ("Mod_IsSaveGame", Value::U8(1)),
        ("Mod_Tag", text(area)),
        ("Mod_Area_list", areas),
        ("Mod_MinPerHour", Value::U8(2)),
        ("Mod_StartYear", Value::U32(0)),
        ("Mod_StartMonth", Value::U8(1)),
        ("Mod_StartDay", Value::U8(1)),
        ("Mod_StartHour", Value::U8(3)),
        ("Mod_PauseTime", Value::U32(3 * 120_000)),
        ("Mod_NextObjId0", Value::U32(6)),
        ("Mod_PlayerList", list([player])),
        ("EventQueue", list([event])),
        ("OF_A_MOD", Value::I32(5)),
    ];
    let mut archive = ArchiveWriter::new();
    let header = [("Tag", text(area)), ("OnEnter", name("enter"))];
    archive.add(resref(area), ResType::GIT, &gff(&area_file));
    archive.add(resref(area), ResType::ARE, &gff(&header));
    archive.add(resref("module"), ResType::IFO, &gff(&module));
    archive.into_erf(ArchiveKind::Mod, ErfStamp { year: 0, day: 0, description: 0 })
}

/// The file of a companion with 40 hit points, of which this many are left. It has a blaster that nobody shares.
fn companion_file(tag: &str, hit_points: i16) -> Vec<u8> {
    let state = [
        ("HitPoints", Value::I16(40)),
        ("CurrentHitPoints", Value::I16(hit_points)),
        ("JoiningXP", Value::I32(300)),
        ("ScriptSpawn", name("spawn")),
        ("Equip_ItemList", list([object(16, 77, "blaster_of_its_own", 0.0, &[("BaseItem", Value::I32(1))])])),
        ("OF_A_MOD", Value::I32(5)),
    ];
    let companion = object(u32::MAX, 900, tag, 6.0, &state);
    Gff::new(*b"UTC ", companion).write()
}

pub fn gff(file: &[(&str, Value)]) -> Vec<u8> {
    Gff::new(*b"GFF ", fields(u32::MAX, file)).write()
}

/// The files of a save in which the party is in the first of two modules.
pub fn save_files() -> BTreeMap<&'static str, Vec<u8>> {
    let standing = |of: u32, with: u32, value: u32| {
        let labels = ["FactionID1", "FactionID2", "FactionRep"];
        fields(0, &labels.into_iter().zip([of, with, value].map(Value::U32)).collect::<Vec<_>>())
    };
    let factions =
        [("FactionList", list([0, 1, 2].map(Struct::new))), ("RepList", list([standing(0, 1, 5), standing(2, 1, 60)]))];
    let item = |tag: &str, count: u16| {
        fields(
            0,
            &[
                ("Tag", text(tag)),
                ("StackSize", Value::U16(count)),
                ("DescIdentified", Value::LocString(LocString::default())),
            ],
        )
    };
    let mut archive = ArchiveWriter::new();
    for (number, tag, hit_points) in [(1, "Friend", 25), (2, "Smith", 40), (4, "Pilot", -3)] {
        archive.add(resref(&format!("availnpc{number}")), ResType::UTC, &companion_file(tag, hit_points));
    }
    archive.add(resref("first"), ResType::SAV, &module_archive("first"));
    let items = list([item("medpac", 3), item("armband", 1)]);
    archive.add(resref("inventory"), ResType::RES, &gff(&[("ItemList", items)]));
    archive.add(resref("repute"), ResType::FAC, &gff(&factions));
    archive.add(resref("second"), ResType::SAV, &module_archive("second"));
    let named = |name: &str| list([fields(0, &[("Name", text(name))])]);
    let globals = [
        ("CatBoolean", named("DONE")),
        ("ValBoolean", Value::Binary(vec![0x80])),
        ("CatNumber", named("OF_A_MOD")),
        ("ValNumber", Value::Binary(vec![255])),
    ];
    // The second companion travels along, and so does the fifth, who has fallen. The third waits somewhere.
    let companion = |number: u32| {
        let available = [1, 2, 4].contains(&number);
        fields(0, &[("PT_NPC_AVAIL", Value::U8(available.into())), ("PT_NPC_SELECT", Value::U8((number != 2).into()))])
    };
    let member =
        |number: i32, leads: u8| fields(0, &[("PT_MEMBER_ID", Value::I32(number)), ("PT_IS_LEADER", Value::U8(leads))]);
    let quest = |tag: &str, state: i32, time: u32| {
        let when = [("JNL_Date", Value::U32(0)), ("JNL_Time", Value::U32(time))];
        fields(0, &[&[("JNL_PlotID", text(tag)), ("JNL_State", Value::I32(state))][..], &when].concat())
    };
    let map = [
        ("GlxyMapNumPnts", Value::U32(16)),
        ("GlxyMapPlntMsk", Value::U32(0b110 | 0b100 << 16)),
        ("GlxyMapSelPnt", Value::I32(2)),
    ];
    let notice = [("PT_FB_MSG_MSG", text("a warning")), ("PT_FB_MSG_COLOR", Value::U8(1))];
    let talk = [("PT_DLG_MSG_SPKR", text("Cook")), ("PT_DLG_MSG_MSG", text("Soup is ready."))];
    let party = [
        ("PT_GOLD", Value::U32(250)),
        ("PT_TUT_WND_SHOWN", Value::Binary(vec![1, 0, 2, 0, 0, 0])),
        ("PT_XP_POOL", Value::I32(1500)),
        ("PT_NUM_MEMBERS", Value::U8(2)),
        ("PT_MEMBERS", list([member(1, 1), member(4, 0)])),
        ("PT_AVAIL_NPCS", Value::List((0..9).map(companion).collect())),
        ("PT_AISTATE", Value::I32(2)),
        ("GlxyMap", Value::Struct(fields(0, &map))),
        ("PT_PAZAAKCARDS", list([4, 0].map(|count| fields(0, &[("PT_PAZAAKCOUNT", Value::I32(count))])))),
        ("PT_PAZSIDELIST", list([7, -1].map(|card| fields(0, &[("PT_PAZSIDECARD", Value::I32(card))])))),
        ("PT_FB_MSG_LIST", list([fields(0, &notice)])),
        ("PT_DLG_MSG_LIST", list([fields(0, &talk)])),
        ("PT_COST_MULT_LIST", list([1.0, 1.5].map(|factor| fields(0, &[("PT_COST_MULT_VALUE", Value::F32(factor))])))),
        ("JNL_SortOrder", Value::I32(1)),
        ("JNL_Entries", list([quest("later", 30, 9000), quest("first", 10, 500)])),
        ("OF_A_MOD", Value::I32(5)),
    ];
    BTreeMap::from([
        ("savenfo.res", gff(&[("LASTMODULE", text("First")), ("TIMEPLAYED", Value::U32(77))])),
        ("PARTYTABLE.res", gff(&party)),
        ("GLOBALVARS.res", gff(&globals)),
        ("SAVEGAME.sav", archive.into_erf(ArchiveKind::Mod, ErfStamp { year: 0, day: 0, description: 0 })),
    ])
}

pub fn read(files: &BTreeMap<&str, Vec<u8>>) -> Result<OriginalSave, LoadError> {
    OriginalSave::from_files(|name| {
        let missing = || ReadError::File { path: name.into(), cause: io::ErrorKind::NotFound.into() };
        files.get(name).cloned().ok_or_else(missing)
    })
}

/// The files of a module in which nobody has been, as the game has them.
pub fn module_files(area: &str) -> [(ResId, Vec<u8>); 3] {
    let areas = list([fields(6, &[("Area_Name", name(area))])]);
    [
        (
            ResId::new(resref("module"), ResType::IFO),
            gff(&[("Mod_Area_list", areas), ("Mod_MinPerHour", Value::U8(2))]),
        ),
        (ResId::new(resref(area), ResType::ARE), gff(&[])),
        (ResId::new(resref(area), ResType::GIT), gff(&[])),
    ]
}

/// The content of such a module.
pub fn new_module(area: &str) -> Content {
    let mut content = Content::new(Game::K1);
    module_files(area).into_iter().for_each(|(id, bytes)| content.add(id, bytes));
    content
}

/// The folders with saves below `folder`.
pub fn saves(folder: &Path, found: &mut Vec<PathBuf>) {
    if folder.join("SAVEGAME.sav").is_file() {
        found.push(folder.to_owned());
        return;
    }
    let inner = folder.read_dir().expect("a readable folder").map(|entry| entry.expect("a readable entry").path());
    let mut inner: Vec<PathBuf> = inner.filter(|path| path.is_dir()).collect();
    inner.sort();
    inner.iter().for_each(|path| saves(path, found));
}
