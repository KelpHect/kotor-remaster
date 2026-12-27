//! Writing worlds as saves of the original.

use crate::common;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::{env, fs, io};

use crate::common::saved::{module_files, new_module, read, save_files, saves};
use crate::common::{Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Archive, ArchiveWriter, Game, Install, ResId, ResType, RimLayout, made_up};
use ke_game::area::Destination;
use ke_game::movement::Order;
use ke_game::object::Object;
use ke_game::save::{Export, Header, OriginalSave};
use ke_game::task::Task;
use ke_game::{Content, Output, World, journal, module, view};
use ke_math::Vec3;
use ke_rules::testing::sheet;

/// The files of a save by their names.
type Files = BTreeMap<&'static str, Vec<u8>>;

/// Writes a world. `source` is the save that it comes from.
fn write(world: &World, content: &Content, install: &Install, source: Option<&OriginalSave>) -> Files {
    let header = Header::of(world, content, "a name");
    // A black picture of 256 by 256 pixels.
    let mut picture = vec![0; 18 + 256 * 256 * 3];
    [picture[2], picture[13], picture[15], picture[16]] = [2, 1, 1, 24];
    let export = Export { world, content, install, source, header: &header, picture: &picture, date: [126, 1] };
    export.files().expect("the files of a save")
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

    /// Compares a save with the same one written again.
    fn compare_saves(&mut self, old: &Files, new: &Files, here: ResId) {
        let gff = |bytes: &[u8]| Gff::read(bytes).expect("a GFF file").root;
        for name in ["PARTYTABLE.res", "GLOBALVARS.res"] {
            self.compare(name, &gff(&old[name]), &gff(&new[name]));
        }
        let [old, new] = [old, new]
            .map(|files| Archive::from_bytes("SAVEGAME.sav", files["SAVEGAME.sav"].clone()).expect("an archive"));
        // An automatic save is written on the way into a module, which can be one that nobody has seen yet.
        let is_new = old.find(here).is_none();
        let ids = |archive: &Archive| archive.entries().iter().map(|entry| entry.id).collect::<Vec<_>>();
        let known: Vec<ResId> = ids(&new).into_iter().filter(|id| !is_new || *id != here).collect();
        assert_eq!(ids(&old), known);
        for old_entry in old.entries() {
            let new_entry = new.find(old_entry.id).expect("an entry");
            let (before, after) = (old.read(old_entry).expect("a file"), new.read(new_entry).expect("a file"));
            if before == after {
                continue;
            }
            if old_entry.id.kind != ResType::SAV {
                self.compare(&old_entry.id.to_string(), &gff(&before), &gff(&after));
                continue;
            }
            assert_eq!(old_entry.id, here, "nobody has touched it");
            let [before, after] =
                [old.open_inner(old_entry), new.open_inner(new_entry)].map(|it| it.expect("an archive"));
            for (old_entry, new_entry) in before.entries().iter().zip(after.entries()) {
                assert_eq!(old_entry.id, new_entry.id);
                let (old, new) = (before.read(old_entry).expect("a file"), after.read(new_entry).expect("a file"));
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
                self.compare(old_entry.id.kind.extension().unwrap_or_default(), &gff(&old), &file);
            }
        }
    }

    /// Fails when there is anything but what this engine says in another way, and what has no place in it yet.
    fn check(mut self) {
        let known = |what: &str| {
            // Companions come into the module anew. They and what they wear get new numbers then, look around again and
            // come to life once more.
            let anew = ["/ObjectId", "/AreaId", "/CreatnScrptFird", "/ZPosition"];
            if what.starts_with("availnpc") && anew.iter().any(|part| what.contains(part)) {
                return true;
            }
            let parts = [
                // A walk to an object needs no second action that looks whether it is there.
                "/ActionList",
                // Everybody has forgotten whom it had noticed.
                "/PerceptionList",
                // Nobody reads it: see Continuation::to_save.
                "/StackSize",
                // Numbers go on through all modules.
                "/Mod_NextObjId0",
                "/Mod_Effect_NxtId",
                // The player's character had this number in an earlier module.
                "/EffectList/CreatorId",
                // It comes to life again in every loaded game.
                "ifo/Mod_PlayerList/CreatnScrptFird",
                // Somebody has given the character another name. The original then takes the one before it for another
                // player.
                "ifo/Mod_PlayerList (length)",
                // Bags that appear half a second later, whose object the original has lost by then.
                "ifo/EventQueue",
                // The game has mods that declare more variables than when the game was saved.
                "GLOBALVARS.res/",
            ];
            parts.iter().any(|part| what.contains(part))
        };
        self.0.retain(|what, _| !known(what));
        assert!(self.0.is_empty(), "{:#?}", self.0);
    }
}

/// A game with two modules in which nobody has been.
fn game(test: &str) -> Install {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("exports-{test}"));
    match fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => panic!("{error}"),
        _ => {}
    }
    made_up::install(&folder, Game::K1, &[]);
    fs::create_dir_all(folder.join("modules")).expect("the folder can be written");
    for name in ["first", "second"] {
        let mut archive = ArchiveWriter::new();
        module_files(name).iter().for_each(|(id, bytes)| archive.add(id.name, id.kind, bytes));
        let file = folder.join(format!("modules/{name}.rim"));
        fs::write(file, archive.into_rim(RimLayout::Spaced)).expect("the folder can be written");
    }
    Install::open(folder).expect("a game")
}

/// The world of a save after everybody has arrived. Its module is one of the made-up game.
fn world(save: &OriginalSave) -> Play {
    let content = new_module(save.module().as_str());
    let world = save.world(&content).expect("a whole world");
    let mut play = Play { world, content, output: Output::default() };
    for _ in 0..5 {
        play.step();
    }
    play
}

/// What there is to say about the objects in the area and about the party, without the numbers of objects.
fn state(world: &World) -> Vec<String> {
    let name = |id| world.objects.get(id).map_or_else(|| "nobody".to_owned(), |object| object.tag().to_string());
    let describe = |object: &Object| {
        let goods = object.creature().map(|creature| {
            let worn = creature.goods.worn.iter().map(|(slot, id)| format!("{slot:?} {}", name(id)));
            worn.chain(creature.goods.carried.items().iter().map(|id| name(*id))).collect::<Vec<_>>()
        });
        // Companions begin to follow anew in every world.
        let follows = |task: &Task| *task == Task::Move(Order::FollowLeader);
        let tasks = object.tasks.waiting().filter(|task| !follows(task)).count();
        let place = object.position();
        format!(
            "{} {place:?} {}/{} {:?} {tasks} {goods:?}",
            object.tag(),
            object.hit_points,
            object.max_hit_points,
            object.locals
        )
    };
    let mut list: Vec<_> =
        world.objects.placed().iter().filter_map(|id| world.objects.get(*id)).map(describe).collect();
    list.sort();
    let party = &world.party;
    let companions = party.companions.iter().map(|companion| (companion.available, companion.selectable));
    list.push(format!("{:?} {:?}", party.members().iter().map(|id| name(*id)).collect::<Vec<_>>(), party.joined()));
    list.push(format!("{:?} {:?} {}", companions.collect::<Vec<_>>(), party.galaxy, party.experience));
    let items = world.supplies.items.items().iter().map(|id| name(*id));
    list.push(format!("{:?} {:?} {:?}", items.collect::<Vec<_>>(), world.supplies.purse, world.supplies.cards));
    let quests = world.journal.quests().map(|quest| format!("{} {} {:?}", quest.tag, quest.state, quest.since));
    list.push(format!("{:?} {:?}", quests.collect::<Vec<_>>(), world.journal.open.order));
    list.push(format!("{:?} {:?}", world.messages, world.minigame.pazaak.side_deck));
    list.push(format!("{:?}", view(world, &Content::new(Game::K1), &Output::default()).menu.talk));
    list.push(format!("{:?} {:?} {}", world.factions, world.globals, world.clock.time_of_day().minute));
    list.push(format!("{:?}", world.visits.modules.keys().collect::<Vec<_>>()));
    list
}

#[test]
fn what_nobody_has_touched_is_written_as_it_was() {
    let install = game("untouched");
    // The made-up files only have what matters, so everything gets its form first.
    let first = world(&read(&save_files()).expect("a whole save"));
    let files = write(&first.world, &first.content, &install, None);
    let save = read(&files).expect("a whole save");
    let world = save.world(&first.content).expect("a whole world");
    let again = write(&world, &first.content, &install, Some(&save));
    let mut found = Differences::default();
    found.compare_saves(&files, &again, ResId::new(resref("first"), ResType::SAV));
    found.check();
}

#[test]
fn a_world_is_written_without_a_save_behind_it() {
    let install = game("from-nothing");
    let before = world(&read(&save_files()).expect("a whole save"));
    let files = write(&before.world, &before.content, &install, None);
    let after = world(&read(&files).expect("a whole save"));
    assert_eq!(state(&after.world), state(&before.world));
}

#[test]
fn what_has_happened_since_is_in_the_save() {
    let (files, install) = (save_files(), game("since"));
    let save = read(&files).expect("a whole save");
    let mut before = world(&save);
    for _ in 0..300 {
        before.step();
    }
    let guard = before.world.objects.by_tag(b"guard")[0];
    before.world.objects.set_position(guard, Vec3::new(3.0, 4.0, 0.0));
    let object = before.world.objects.get_mut(guard).expect("it is there");
    object.hit_points = 3;
    object.tasks.clear();
    before.world.supplies.purse.credits -= 50;
    journal::advance(&mut before.world, &before.content, &"first".into(), 40);
    before.world.party.companions[7].available = true;

    let files = write(&before.world, &before.content, &install, Some(&save));
    let after = world(&read(&files).expect("a whole save"));
    assert_eq!(state(&after.world), state(&before.world));

    // Nobody here knows the fields of the mod, but they are still there.
    let archive = Archive::from_bytes("SAVEGAME.sav", files["SAVEGAME.sav"].clone()).expect("an archive");
    let module = ResId::new(resref("first"), ResType::SAV);
    let module = archive.open_inner(archive.find(module).expect("the module")).expect("an archive");
    let find = |archive: &Archive, name: &str, kind: ResType| {
        let entry = archive.find(ResId::new(resref(name), kind)).expect("a file");
        Gff::read(&archive.read(entry).expect("a file")).expect("a GFF file").root
    };
    let area = find(&module, "first", ResType::GIT);
    let guard = area.list("Creature List").iter().find(|creature| creature.string("Tag") == Some(b"guard"));
    let from_the_mod = [
        Gff::read(&files["PARTYTABLE.res"]).expect("a GFF file").root,
        find(&archive, "availnpc1", ResType::UTC),
        find(&archive, "availnpc2", ResType::UTC),
        find(&module, "module", ResType::IFO),
        guard.expect("the guard").clone(),
        area,
    ];
    for file in from_the_mod {
        assert_eq!(file.i32("OF_A_MOD"), Some(5), "{:?}", file.fields.first());
    }
}

/// Writes a save to a folder and lets the project's checker of original saves look at it (tools/resources/kotor_save.py).
fn check_with_tool(folder: &str, files: &Files) {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(folder);
    fs::create_dir_all(&folder).expect("the folder can be written");
    for (name, bytes) in files {
        fs::write(folder.join(name), bytes).expect("the folder can be written");
    }
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/resources/kotor_save.py");
    let run = Command::new("python").arg(tool).args(["validate", "--redact"]).arg(&folder).output();
    let run = run.expect("Python is there");
    let said = String::from_utf8_lossy(&run.stdout);
    println!("{}: {said}", folder.display());
    assert!(run.status.success(), "{said}{}", String::from_utf8_lossy(&run.stderr));
}

/// A campaign that has seen two modules, which the original's files don't stand behind.
fn check_campaign(install: &Install, [first, second]: [&str; 2]) {
    let content = common::load(install, first);
    let mut play = Play { world: common::begin(&content, first), content, output: Output::default() };
    let player = play.world.party.player;
    let player = play.world.objects.get_mut(player).and_then(Object::creature_mut).expect("a creature");
    player.sheet = sheet(0, 5);
    (0..300).for_each(|_| drop(play.step()));
    play.content = common::load(install, second);
    let way = Destination::entry(resref(second));
    module::open(&mut play.world, &play.content, &way).expect("the module opens");
    (0..300).for_each(|_| drop(play.step()));
    let files = write(&play.world, &play.content, install, None);
    check_with_tool(&format!("000002 - {second}"), &files);
    let save = read(&files).expect("a whole save");
    let again = save.world(&play.content).expect("a whole world");
    assert_eq!(again.visits.modules.len(), 1);
    let count = |world: &World| world.objects.placed().len();
    assert!(count(&again).abs_diff(count(&play.world)) < 2, "{} {}", count(&again), count(&play.world));
}

#[test]
#[ignore = "needs KOTOR_INSTALL and Python"]
fn the_checker_accepts_a_campaign_of_the_first_game() {
    check_campaign(&common::install("KOTOR_INSTALL"), ["end_m01aa", "tar_m02ac"]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL and Python"]
fn the_checker_accepts_a_campaign_of_the_second_game() {
    check_campaign(&common::install("KOTOR2_INSTALL"), ["101per", "102per"]);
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
    let texts = Arc::new(install.talk_table().expect("the texts"));
    let mut folders = Vec::new();
    saves(Path::new(&folder), &mut folders);
    let few = folders.len().div_ceil(40);
    let mut found = Differences::default();
    for folder in folders.iter().step_by(few) {
        println!("{}", folder.display());
        let save = OriginalSave::read(folder).expect("a whole save");
        let mut resources = install.resources().clone();
        resources.mount_module(save.module(), None).expect("the module");
        let content = Content::read(Game::K1, Arc::clone(&texts), &resources).expect("readable files");
        let world = save.world(&content).expect("a whole world");
        let again = write(&world, &content, &install, Some(&save));
        let names = ["PARTYTABLE.res", "GLOBALVARS.res", "SAVEGAME.sav"];
        let old = names.map(|name| (name, fs::read(folder.join(name)).expect("a file")));
        found.compare_saves(&Files::from(old), &again, ResId::new(save.module(), ResType::SAV));
    }
    found.check();
}
