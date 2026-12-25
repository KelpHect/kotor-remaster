//! Loading saves of the original.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, io};

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, LocString, Struct, Value};
use ke_formats::{Archive, ArchiveKind, ArchiveWriter, ErfStamp, Game, Install, ReadError, ResId, ResType};
use ke_frame::StepInput;
use ke_game::object::{Object, ObjectType};
use ke_game::save::{Export, Header, LoadError, OriginalSave};
use ke_game::{Content, Output, World, module, step};
use ke_math::Vec3;
use ke_script::{Action, Fault};

fn fields(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    fields.iter().for_each(|(label, value)| structure.set(label, value.clone()));
    structure
}

fn text(text: &str) -> Value {
    Value::String(text.into())
}

fn name(name: &str) -> Value {
    Value::ResRef(name.into())
}

fn list<const N: usize>(items: [Struct; N]) -> Value {
    Value::List(items.into())
}

/// An object with this number, at this x.
fn object(id: u32, number: u32, tag: &str, x: f32, more: &[(&str, Value)]) -> Struct {
    let first = [("ObjectId", Value::U32(number)), ("Tag", text(tag))];
    let place = ["XPosition", "X"].map(|label| (label, Value::F32(x)));
    let look = [("XOrientation", Value::F32(0.0)), ("YOrientation", Value::F32(1.0))];
    fields(id, &[&first[..], &place, &look, more].concat())
}

/// A piece of a script that prints a text and then the tag of `object`, which it has on its stack.
fn piece(id: u32, says: &str, object: u32) -> Value {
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
const PLAYER: u32 = 0x7fff_fffd;

/// The archive of a module with two creatures and a door. The guard has a task that takes a minute, one that prints, and one
/// that nobody knows. In half a minute somebody lets the door print.
fn module_archive(area: &str) -> Vec<u8> {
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
    ];
    let creatures = [object(4, 2, "Guard", 1.0, &guard), object(4, 3, "Cook", 2.0, &[("ScriptSpawn", name("spawn"))])];
    let door = object(8, 4, "Gate", 9.0, &[("OpenState", Value::U8(1)), ("HP", Value::I16(5))]);
    let settings = [("RestrictMode", Value::U8(1)), ("Unescapable", Value::U8(1))];
    let area_file = [
        ("Creature List", list(creatures)),
        ("Door List", list([door])),
        ("AreaProperties", Value::Struct(fields(100, &settings))),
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
        ("Mod_NextObjId0", Value::U32(6)),
        ("Mod_PlayerList", list([player])),
        ("EventQueue", list([event])),
    ];
    let mut archive = ArchiveWriter::new();
    let header = [("Tag", text(area)), ("OnEnter", name("enter"))];
    archive.add(resref(area), ResType::GIT, &gff(&area_file));
    archive.add(resref(area), ResType::ARE, &gff(&header));
    archive.add(resref("module"), ResType::IFO, &gff(&module));
    archive.into_erf(ArchiveKind::Mod, ErfStamp { year: 0, day: 0, description: 0 })
}

fn gff(file: &[(&str, Value)]) -> Vec<u8> {
    Gff::new(*b"GFF ", fields(u32::MAX, file)).write()
}

/// The files of a save in which the party is in the first of two modules.
fn save_files() -> BTreeMap<&'static str, Vec<u8>> {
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
    archive.add(
        resref("inventory"),
        ResType::RES,
        &gff(&[("ItemList", list([item("medpac", 3), item("armband", 1)]))]),
    );
    archive.add(resref("repute"), ResType::FAC, &gff(&factions));
    archive.add(resref("first"), ResType::SAV, &module_archive("first"));
    archive.add(resref("second"), ResType::SAV, &module_archive("second"));
    let named = |name: &str| list([fields(0, &[("Name", text(name))])]);
    let globals = [
        ("CatBoolean", named("DONE")),
        ("ValBoolean", Value::Binary(vec![0x80])),
        ("CatNumber", named("OF_A_MOD")),
        ("ValNumber", Value::Binary(vec![255])),
    ];
    let party = [
        ("PT_GOLD", Value::U32(250)),
        ("PT_PAZAAKCARDS", list([4, 0].map(|count| fields(0, &[("PT_PAZAAKCOUNT", Value::I32(count))])))),
        ("PT_COST_MULT_LIST", list([1.0, 1.5].map(|factor| fields(0, &[("PT_COST_MULT_VALUE", Value::F32(factor))])))),
    ];
    BTreeMap::from([
        ("savenfo.res", gff(&[("LASTMODULE", text("First")), ("TIMEPLAYED", Value::U32(77))])),
        ("PARTYTABLE.res", gff(&party)),
        ("GLOBALVARS.res", gff(&globals)),
        ("SAVEGAME.sav", archive.into_erf(ArchiveKind::Mod, ErfStamp { year: 0, day: 0, description: 0 })),
    ])
}

fn read(files: &BTreeMap<&str, Vec<u8>>) -> Result<OriginalSave, LoadError> {
    OriginalSave::from_files(|name| {
        let missing = || ReadError::File { path: name.into(), cause: io::ErrorKind::NotFound.into() };
        files.get(name).cloned().ok_or_else(missing)
    })
}

/// The files of a module in which nobody has been, as the game has them.
fn new_module(area: &str) -> Content {
    let mut content = Content::new(Game::K1);
    let areas = list([fields(6, &[("Area_Name", name(area))])]);
    content.add(
        ResId::new(resref("module"), ResType::IFO),
        gff(&[("Mod_Area_list", areas), ("Mod_MinPerHour", Value::U8(2))]),
    );
    content.add(ResId::new(resref(area), ResType::ARE), gff(&[]));
    content.add(ResId::new(resref(area), ResType::GIT), gff(&[]));
    content
}

fn play(files: &BTreeMap<&str, Vec<u8>>) -> Play {
    let save = read(files).expect("a whole save");
    let content = new_module(save.module().as_str());
    let world = save.world(&content).expect("a whole world");
    let mut play = Play { world, content, output: Output::recording() };
    let print = Code::new().call(Action::GetEnteringObject).call(Action::GetTag).call(Action::PrintString);
    play.script("enter", print.call(Action::GetLoadFromSaveGame).call(Action::PrintInteger).end());
    play.script("spawn", Code::new().object(0).call(Action::GetTag).call(Action::PrintString).end());
    play
}

fn one(world: &World, tag: &str) -> Object {
    let [id] = *world.objects.by_tag(tag.as_bytes()) else { panic!("there isn't exactly one {tag}") };
    world.objects.get(id).expect("it is there").clone()
}

#[test]
fn a_save_becomes_a_world() {
    let mut play = play(&save_files());
    let world = &play.world;
    assert_eq!((world.module.name, world.clock.time_of_day().hour), (resref("first"), 3));
    let (guard, cook, gate) = (one(world, "guard"), one(world, "cook"), one(world, "gate"));
    let player = world.party.player;
    assert_eq!((guard.hit_points, guard.max_hit_points, guard.commandable), (7, 20, false));
    assert_eq!([0, 1, 95].map(|switch| guard.locals.switch(switch)), [1, 0, i32::MIN]);
    assert_eq!((guard.locals.number(1), guard.ears.patterns.clone()), (200, vec![(9, "help".into())]));
    let noticed = &guard.creature().expect("a creature").routine.senses;
    let of = |id| noticed.of(id).map(|noticed| (noticed.seen, noticed.heard));
    assert_eq!((of(cook.id()), of(player)), (Some((true, false)), Some((true, true))));
    assert_eq!(guard.tasks.waiting().len(), 2, "what nobody knows is left out");
    assert_eq!(gate.position(), Vec3::new(9.0, 0.0, 0.0));
    assert!(world.area.restricted && world.area.unescapable);
    assert_eq!(
        (world.factions.standing(0, 1), world.factions.standing(2, 1), world.factions.standing(1, 2)),
        (5, 60, 100)
    );
    assert_eq!(world.globals.get("done"), Some(&ke_game::Global::Boolean(true)));
    assert_eq!(world.globals.get("of_a_mod"), Some(&ke_game::Global::Number(-1)));

    let supplies = &world.supplies;
    let tags = supplies.items.items().iter().map(|id| world.objects.get(*id).expect("an item"));
    let tags: Vec<_> = tags.map(|item| (item.tag().to_string(), item.item().expect("an item").count)).collect();
    assert_eq!(tags, [("medpac".to_owned(), 3), ("armband".to_owned(), 1)], "in the order of the save");
    assert_eq!((supplies.purse.credits, supplies.cards[0], supplies.price_factors.len()), (250, 4, 1));
    assert_eq!(one(world, "blaster").item().expect("an item").holder, guard.id());
    assert_eq!(world.campaign.played(), 77);

    // The guard was alive when the game was saved, the cook wasn't yet.
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed, ["cook", "", "1"], "the player comes in once more, and scripts can tell why");
    let object = play.world.objects.get(player).expect("it is there");
    assert_eq!((object.position().x, object.orientation, object.hit_points), (5.0, Vec3::Y, 12));

    // The clock goes on where it was, so the event comes half a minute after loading, and the task after a minute.
    let mut late = Vec::new();
    for steps in 6..3700 {
        play.step();
        late.extend(play.output.printed.drain(..).map(|text| (steps / 60, text)));
    }
    assert_eq!(late, [(30, "late".into()), (30, "guard".into()), (60, "then".into()), (60, "blaster".into())]);
}

#[test]
fn both_modules_have_the_same_numbers_in_the_save_but_not_in_the_world() {
    let mut play = play(&save_files());
    for _ in 0..5 {
        play.step();
    }
    let first = one(&play.world, "guard").id();
    play.world.destination = Some(ke_game::area::Destination::entry(resref("second")));
    play.content = new_module("second");
    play.script("spawn", Code::new().end());
    play.script("enter", Code::new().call(Action::GetLoadFromSaveGame).call(Action::PrintInteger).end());
    let destination = play.world.destination.clone().expect("it was just set");
    module::open(&mut play.world, &play.content, &destination).expect("the module opens");
    let guard = one(&play.world, "guard");
    assert!(guard.id() != first, "{first}");
    let cook = one(&play.world, "cook").id();
    let senses = &guard.creature().expect("a creature").routine.senses;
    assert!(senses.of(cook).is_some());
    assert_eq!(senses.of(play.world.party.player), None, "the player had that number on an earlier visit");
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed, ["0"], "nobody loads a game by walking");
}

#[test]
fn an_automatic_save_goes_on_with_the_journey() {
    let mut files = save_files();
    let journey = [
        ("STARTWAYPOINT", text("gate")),
        ("TIME_YEAR", Value::U32(0)),
        ("TIME_MONTH", Value::U8(1)),
        ("TIME_DAY", Value::U8(2)),
        ("TIME_HOUR", Value::U8(4)),
    ];
    let information = [
        ("LASTMODULE", text("second")),
        ("PCAUTOSAVE", Value::U8(1)),
        ("AUTOSAVEPARAMS", Value::Struct(fields(0, &journey))),
    ];
    let player = object(48_813, PLAYER, "", 5.0, &[("CurrentHitPoints", Value::I16(12))]);
    files.insert("savenfo.res", gff(&information));
    files.insert("pifo.ifo", gff(&[("Mod_PlayerList", list([player]))]));
    let mut play = play(&files);
    assert_eq!((play.world.module.name, play.world.clock.time_of_day().hour), (resref("second"), 4));
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed.last().map(String::as_str), Some("0"), "the party arrives as it would without the save");
    let player = play.world.objects.get(play.world.party.player).expect("it is there");
    assert_eq!(player.position(), Vec3::ZERO, "the entry of the module, not the place where it left the last one");
}

#[test]
fn a_damaged_save_is_an_error() {
    let files = save_files();
    for name in ["savenfo.res", "PARTYTABLE.res", "GLOBALVARS.res", "SAVEGAME.sav"] {
        let mut missing = files.clone();
        missing.remove(name);
        assert!(matches!(read(&missing), Err(LoadError::File(_))), "{name}");
    }
    let nameless = BTreeMap::from([("savenfo.res", gff(&[]))]);
    assert!(matches!(read(&nameless), Err(LoadError::Lacks("module"))));

    let whole = &files["SAVEGAME.sav"];
    for length in (0..whole.len()).step_by(211) {
        let mut cut = files.clone();
        cut.insert("SAVEGAME.sav", whole[..length].to_vec());
        assert!(read(&cut).is_err(), "{length} bytes");
    }
    // Wrong bytes give another world or an error, but never a panic.
    let content = new_module("first");
    for place in (0..whole.len()).step_by(37) {
        let mut wrong = files.clone();
        let mut bytes = whole.clone();
        bytes[place] ^= 0x55;
        wrong.insert("SAVEGAME.sav", bytes);
        if let Ok(save) = read(&wrong) {
            let _ = save.world(&content);
        }
    }
}

/// The folders with saves below `folder`.
fn saves(folder: &Path, found: &mut Vec<PathBuf>) {
    if folder.join("SAVEGAME.sav").is_file() {
        found.push(folder.to_owned());
        return;
    }
    let inner = folder.read_dir().expect("a readable folder").map(|entry| entry.expect("a readable entry").path());
    let mut inner: Vec<PathBuf> = inner.filter(|path| path.is_dir()).collect();
    inner.sort();
    inner.iter().for_each(|path| saves(path, found));
}

/// KOTOR_SAVES names a folder with saves of the first game. Every one becomes a world that goes on for some seconds.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR_SAVES"]
fn the_player_s_own_saves_go_on() {
    let (Some(folder), Some(install)) = (env::var_os("KOTOR_SAVES"), env::var_os("KOTOR_INSTALL")) else {
        eprintln!("KOTOR_SAVES or KOTOR_INSTALL isn't set, no saves were read");
        return;
    };
    let install = Install::open(install).expect("the game");
    let texts = std::sync::Arc::new(install.talk_table().expect("the texts"));
    let mut folders = Vec::new();
    saves(Path::new(&folder), &mut folders);
    assert!(!folders.is_empty(), "there are no saves");
    // A folder can hold hundreds, and those next to each other are much alike.
    let few = folders.len().div_ceil(40);
    for folder in folders.iter().step_by(few) {
        let save = OriginalSave::read(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        let mut resources = install.resources().clone();
        resources.mount_module(save.module(), None).expect("the module");
        let content = Content::read(Game::K1, std::sync::Arc::clone(&texts), &resources).expect("readable files");
        let mut world = save.world(&content).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        let creatures = world.objects.of_type(ObjectType::Creature).count();
        assert!(creatures > 0 && world.objects.placed().len() > creatures, "{}", folder.display());
        let mut output = Output::default();
        for _ in 0..600 {
            step(&mut world, &content, &StepInput::default(), &mut output);
            for error in &output.failed {
                assert!(matches!(error.fault, Fault::Refused(_)), "{}: {error}", folder.display());
            }
            if world.destination.is_some() {
                break;
            }
        }
        let same = World::restore(&world.store()).expect("a whole file");
        assert_eq!(same.hash(), world.hash());
    }
    println!("{} of {} saves went on", folders.len().div_ceil(few), folders.len());
}

/// The fields in which structs differ, by their labels: how often, and the first time.
#[derive(Default)]
struct Differences(BTreeMap<String, (u32, String)>);

impl Differences {
    fn note(&mut self, place: String, example: String) {
        self.0.entry(place).or_insert((0, example.chars().take(160).collect())).0 += 1;
    }

    fn compare(&mut self, place: &str, old: &Struct, new: &Struct) {
        if old.id != new.id {
            self.note(format!("{place} (id)"), format!("{} {}", old.id, new.id));
        }
        let labels = |of: &Struct, other: &Struct| {
            let shared = of.fields.iter().filter(|field| other.fields.iter().any(|other| other.label == field.label));
            shared.map(|field| field.label).collect::<Vec<_>>()
        };
        if labels(old, new) != labels(new, old) {
            self.note(format!("{place} (order)"), String::new());
        }
        for field in new.fields.iter().filter(|field| old.get(&field.label.to_string()).is_none()) {
            self.note(format!("{place}/{} (new)", field.label), format!("{:?}", field.value));
        }
        // The original stores all effects, but never reads those that something else brings back.
        let is_read = |effect: &&Struct| {
            effect.u8("SkipOnLoad") != Some(1) && effect.u16("SubType").is_none_or(|lasting| lasting & 7 != 3)
        };
        for field in &old.fields {
            let place = format!("{place}/{}", field.label);
            match (&field.value, new.get(&field.label.to_string())) {
                (Value::List(old), None) if !old.iter().any(|effect| is_read(&effect)) => {}
                (old, None) => self.note(format!("{place} (gone)"), format!("{old:?}")),
                (Value::Struct(old), Some(Value::Struct(new))) => self.compare(&place, old, new),
                (Value::List(old), Some(Value::List(new))) => {
                    let [old, new] = [old, new].map(|list| list.iter().filter(is_read).collect::<Vec<_>>());
                    if old.len() != new.len() {
                        self.note(format!("{place} (length)"), format!("{} {}", old.len(), new.len()));
                    }
                    // Objects with the same x change places whenever they are read.
                    let number = |of: &Struct| of.u32("ObjectId").filter(|_| of.fields.len() > 6);
                    for (at, old) in old.iter().enumerate() {
                        let same = new.iter().find(|new| number(old).is_some() && number(new) == number(old));
                        if let Some(new) = same.or(new.get(at)) {
                            self.compare(&place, old, new);
                        }
                    }
                }
                (old, Some(new)) if old != new => self.note(place, format!("{old:?} {new:?}")),
                _ => {}
            }
        }
    }
}

/// Every save of the original is written again right after it was read. Whatever isn't the same then is a gap.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR_SAVES"]
fn a_save_that_is_written_again_is_the_same() {
    let (Some(folder), Some(install)) = (env::var_os("KOTOR_SAVES"), env::var_os("KOTOR_INSTALL")) else {
        eprintln!("KOTOR_SAVES or KOTOR_INSTALL isn't set, no saves were read");
        return;
    };
    let install = Install::open(PathBuf::from(install)).expect("the game");
    let texts = std::sync::Arc::new(install.talk_table().expect("the texts"));
    let mut folders = Vec::new();
    saves(Path::new(&folder), &mut folders);
    let few = folders.len().div_ceil(40);
    let mut found = Differences::default();
    for folder in folders.iter().step_by(few) {
        let save = OriginalSave::read(folder).expect("a whole save");
        let mut resources = install.resources().clone();
        resources.mount_module(save.module(), None).expect("the module");
        let content = Content::read(Game::K1, std::sync::Arc::clone(&texts), &resources).expect("readable files");
        let world = save.world(&content).expect("a whole world");
        let header = Header::of(&world, &content, "a name");
        let export = Export {
            world: &world,
            content: &content,
            install: &install,
            source: Some(&save),
            header: &header,
            picture: &[],
            date: [0, 0],
        };
        let files = export.files().expect("the files of a save");
        let old = |name: &str| std::fs::read(folder.join(name)).expect("a file");
        let gff = |bytes: &[u8]| Gff::read(bytes).expect("a GFF file").root;
        for name in ["PARTYTABLE.res", "GLOBALVARS.res"] {
            found.compare(name, &gff(&old(name)), &gff(&files[name]));
        }
        let [old, new] = [old("SAVEGAME.sav"), files["SAVEGAME.sav"].clone()]
            .map(|bytes| Archive::from_bytes("SAVEGAME.sav", bytes).expect("an archive"));
        // An automatic save is written on the way into a module, which can be one that nobody has seen yet.
        let here = ResId::new(save.module(), ResType::SAV);
        let is_new = old.find(here).is_none();
        let ids = |archive: &Archive| archive.entries().iter().map(|entry| entry.id).collect::<Vec<_>>();
        let known: Vec<ResId> = ids(&new).into_iter().filter(|id| !is_new || *id != here).collect();
        assert_eq!(ids(&old), known, "{}", folder.display());
        for old_entry in old.entries() {
            let new_entry = new.find(old_entry.id).expect("an entry");
            let (before, after) = (old.read(old_entry).expect("a file"), new.read(new_entry).expect("a file"));
            if before == after {
                continue;
            }
            if old_entry.id.kind != ResType::SAV {
                found.compare(&old_entry.id.to_string(), &gff(&before), &gff(&after));
                continue;
            }
            assert_eq!(old_entry.id.name, save.module(), "{}: nobody has touched it", folder.display());
            let [before, after] =
                [old.open_inner(old_entry), new.open_inner(new_entry)].map(|it| it.expect("an archive"));
            for (old_entry, new_entry) in before.entries().iter().zip(after.entries()) {
                assert_eq!(old_entry.id, new_entry.id);
                let (old, mut new) = (before.read(old_entry).expect("a file"), after.read(new_entry).expect("a file"));
                if old_entry.id.kind == ResType::ARE {
                    assert_eq!(old, new);
                    continue;
                }
                let mut file = gff(&new);
                if let Some(Value::List(events)) = file.get_mut("EventQueue") {
                    // Opening the module has caused this one.
                    let is_load = |event: &Struct| {
                        event.structure("EventData").and_then(|data| data.u16("EventType")) == Some(17)
                    };
                    events.retain(|event| !is_load(event));
                }
                new.clear();
                found.compare(old_entry.id.kind.extension().unwrap_or_default(), &gff(&old), &file);
            }
        }
    }
    // What this engine says in another way, and what still has no place in it.
    let known = |what: &str| {
        let parts = [
            // A walk to an object needs no second action that looks whether it is there.
            "/ActionList",
            // Nobody reads it: see Continuation::to_save.
            "/StackSize",
            // Numbers go on through all modules.
            "/Mod_NextObjId0",
            "/Mod_Effect_NxtId",
            // The player's character had this number in an earlier module.
            "/EffectList/CreatorId",
            // Somebody has given the character another name. The original then takes the one before it for another player.
            "ifo/Mod_PlayerList (length)",
            // Bags that appear half a second later, whose object the original has lost by then.
            "ifo/EventQueue",
            // The game has mods that declare more variables than when the game was saved.
            "GLOBALVARS.res/",
        ];
        parts.iter().any(|part| what.contains(part))
    };
    found.0.retain(|what, _| !known(what));
    assert!(found.0.is_empty(), "{:#?}", found.0);
}
