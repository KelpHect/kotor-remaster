//! The folder with the saved games, and when the game saves itself.

mod common;

use std::path::PathBuf;
use std::{fs, io};

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{CodePage, Game, ResId, ResType, TwoDa};
use ke_game::area::Destination;
use ke_game::save::{Header, LoadError, Save, Saves, Slot};
use ke_game::{World, saves_itself};
use ke_script::Action;

/// A folder that isn't there yet, for one test.
fn folder(test: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("saves-{test}"));
    match fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => panic!("{error}"),
        _ => folder,
    }
}

/// A world in which something has happened, and its header.
fn world() -> (World, Header) {
    let mut play = Play::new(Game::K1);
    play.creature("guard", 1.0);
    play.player(2.0);
    for _ in 0..150 {
        play.step();
    }
    let header =
        Header { area: "Taris - Upper City".into(), ..Header::of(&play.world, &play.content, "Before the race") };
    (play.world, header)
}

fn load(saves: &Saves, name: &str) -> World {
    match saves.load(name) {
        Ok(Save::Own(world)) => *world,
        Ok(Save::Original(_)) => panic!("{name} isn't of the original"),
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn a_game_goes_on_as_it_was_saved() {
    let saves = Saves::new(folder("goes-on"));
    assert_eq!(saves.list(CodePage::Western), [], "the folder isn't even there");
    let (mut world, header) = world();
    let name = saves.save(Slot::New, &header, b"a picture", &world).expect("a new save");
    assert_eq!(name, "000002 - Game1");
    let loaded = load(&saves, &name);
    // Only how old the last save is has changed.
    world.campaign.note_save();
    assert_eq!(loaded, world);
    assert_eq!(saves.picture(&name).as_deref(), Some(&b"a picture"[..]));
}

#[test]
fn the_list_has_every_save_in_the_order_of_the_folders() {
    let saves = Saves::new(folder("list"));
    let (mut world, header) = world();
    let save = |slot, header: &Header, world: &World| saves.save(slot, header, b"", world).expect("a save");
    save(Slot::New, &header, &world);
    world.destination = Some(Destination::entry(resref("tar_m02aa")));
    let on_the_way = Header::of(&world, &ke_game::Content::new(Game::K1), "");
    save(Slot::Automatic, &on_the_way, &world);
    save(Slot::Quick, &Header { played: 7300, has_cheated: true, ..Header::default() }, &world);
    save(Slot::New, &Header { hero: "Zaya".into(), saved: 1_103_000_000, ..header }, &world);

    let list = saves.list(CodePage::Western);
    let folders: Vec<_> = list.iter().map(|save| (save.number, save.folder.as_str())).collect();
    let expected = ["000000 - QUICKSAVE", "000001 - AUTOSAVE", "000002 - Game1", "000003 - Game2"];
    assert_eq!(folders, (0..).zip(expected).collect::<Vec<_>>());
    assert_eq!(
        (list[0].played, list[0].has_cheated, list[0].picture.as_str()),
        (7300, true, "save:000000 - QUICKSAVE")
    );
    assert_eq!(list[1].picture, "load_tar_m02aa", "nobody has seen the place yet");
    assert_eq!(
        (list[2].name.as_str(), list[2].area.as_str(), list[2].played),
        ("Before the race", "Taris - Upper City", 2)
    );
    assert_eq!((list[3].hero.as_str(), list[3].saved), ("Zaya", 1_103_000_000));
}

#[test]
fn a_new_save_gets_a_number_that_is_free() {
    let folder = folder("numbers");
    let saves = Saves::new(&folder);
    let (world, header) = world();
    let save = |slot| saves.save(slot, &header, b"", &world).expect("a save");
    fs::create_dir_all(folder.join("000017 - Game16")).expect("a new folder");
    fs::create_dir_all(folder.join("screenshots")).expect("a new folder");
    assert_eq!(save(Slot::New), "000018 - Game17");
    fs::create_dir_all(folder.join("000999 - Game998")).expect("a new folder");
    assert_eq!(save(Slot::New), "000002 - Game1", "the first that is free");
    assert_eq!(save(Slot::Old("000002 - Game1")), "000002 - Game1");
    assert_eq!(save(Slot::Old("000999 - Game998")), "000003 - Game2", "there is no save in it");
}

#[test]
fn a_save_that_fails_costs_nothing() {
    let folder = folder("fails");
    let saves = Saves::new(&folder);
    let (mut world, header) = world();
    let name = saves.save(Slot::Quick, &header, b"", &world).expect("a save");
    let before = load(&saves, &name);
    // Something is in the way of the new file.
    let blocked = folder.join(&name).join("game.new");
    fs::create_dir_all(&blocked).expect("a new folder");
    world.destination = Some(Destination::entry(resref("elsewhere")));
    let error = saves.save(Slot::Quick, &header, b"", &world).expect_err("it can't be written");
    assert!(error.to_string().contains("000000 - QUICKSAVE"), "{error}");
    assert_eq!(load(&saves, &name), before);

    fs::remove_dir(&blocked).expect("the folder is still there");
    fs::write(&blocked, b"half of a save").expect("what a crash leaves behind");
    saves.save(Slot::Quick, &header, b"", &world).expect("a save");
    assert!(load(&saves, &name).destination.is_some());
    assert!(!blocked.exists());
}

#[test]
fn a_damaged_save_is_an_error() {
    let folder = folder("damaged");
    let saves = Saves::new(&folder);
    let (world, header) = world();
    let name = saves.save(Slot::New, &header, b"a picture", &world).expect("a save");
    let file = folder.join(&name).join("game.save");
    let whole = fs::read(&file).expect("the save");
    for length in (0..whole.len()).step_by(whole.len() / 40) {
        fs::write(&file, &whole[..length]).expect("a file");
        assert!(saves.load(&name).is_err(), "{length} of {} bytes", whole.len());
        saves.list(CodePage::Western);
        saves.picture(&name);
    }
    for place in (0..whole.len()).step_by(whole.len() / 40) {
        let mut wrong = whole.clone();
        wrong[place] ^= 0x55;
        fs::write(&file, &wrong).expect("a file");
        // The picture has no sum, so a wrong pixel is only a wrong pixel.
        if let Ok(Save::Own(loaded)) = saves.load(&name) {
            assert_eq!(loaded.objects, world.objects);
        }
        saves.list(CodePage::Western);
    }
    fs::write(&file, b"KE SAVE\n\xff\xff\xff\xff").expect("a file");
    assert_eq!(saves.list(CodePage::Western), [], "it says that its header is huge");
}

#[test]
fn nobody_leaves_the_folder_by_a_name() {
    let outer = folder("names");
    let saves = Saves::new(outer.join("inner"));
    let (world, header) = world();
    saves.save(Slot::New, &header, b"", &world).expect("a save");
    fs::create_dir_all(outer.join("000005 - Game4")).expect("a new folder");
    for name in ["../000005 - Game4", "..\\000005 - Game4", "..", "", "000002 - Game1/..", "000009 - Game8"] {
        assert!(saves.delete(name).is_err() && matches!(saves.load(name), Err(LoadError::File(_))), "{name}");
    }
    assert!(outer.join("000005 - Game4").exists());
    saves.delete("000002 - Game1").expect("it is there");
    assert_eq!(saves.list(CodePage::Western), []);
}

/// A folder of the original has other files.
#[test]
fn saves_of_the_original_are_listed_and_never_changed() {
    let folder = folder("original");
    let saves = Saves::new(&folder);
    let mut information = Struct::new(u32::MAX);
    for (label, value) in [
        ("SAVEGAMENAME", Value::String(b"Fr\xfch".to_vec())),
        ("AREANAME", Value::String(b"Dantooine - Enclave".to_vec())),
        ("LASTMODULE", Value::String(b"danm13".to_vec())),
        ("TIMEPLAYED", Value::U32(60)),
        ("PORTRAIT0", Value::ResRef(b"po_pmhc4".to_vec())),
        ("SCREENSHOT", Value::String(b"load_danm13".to_vec())),
        ("PCNAME", Value::String(b"Zo\xeb".to_vec())),
        // The first of January 2005, half past six and seven seconds.
        ("TIMESTAMP", Value::U64(127_490_346_070_000_000)),
    ] {
        information.set(label, value);
    }
    let name = "000007 - Game6";
    fs::create_dir_all(folder.join(name)).expect("a new folder");
    let file = Gff::new(*b"NFO ", information).write();
    fs::write(folder.join(name).join("savenfo.res"), &file).expect("a file");

    let [save] = &saves.list(CodePage::Western)[..] else { panic!("one save") };
    assert_eq!((save.number, save.name.as_str(), save.area.as_str()), (7, "Früh", "Dantooine - Enclave"));
    assert_eq!((save.portraits.as_slice(), save.picture.as_str()), (&["po_pmhc4".to_owned()][..], "load_danm13"));
    assert_eq!((save.hero.as_str(), save.saved), ("Zoë", 1_104_561_007));
    fs::write(folder.join(name).join("Screen.tga"), b"a picture").expect("a file");
    assert_eq!(saves.list(CodePage::Western)[0].picture, "save:000007 - Game6");
    assert_eq!(saves.picture(name).as_deref(), Some(&b"a picture"[..]));
    assert!(matches!(saves.load(name), Err(LoadError::File(_))), "it has no archive");

    let (world, header) = world();
    let other = saves.save(Slot::Old(name), &header, b"", &world).expect("a save");
    assert_eq!(other, "000008 - Game7");
    assert_eq!(fs::read(folder.join(name).join("savenfo.res")).expect("a file"), file);
}

#[test]
fn a_table_says_where_the_game_saves_itself() {
    let mut play = Play::new(Game::K1);
    let table =
        "2DA V2.0\n\nmodulename autosaveonenter\nalways always force\nnever never no\nasked asked yes\nold old other\n";
    let table = TwoDa::read(table.as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref("modulesave"), ResType::TWO_DA), table);
    let due = |play: &mut Play| {
        ["always", "never", "asked", "old", "unknown"].map(|module| {
            play.world.destination = Some(Destination::entry(resref(module)));
            [false, true].map(|wants| saves_itself(&play.world, &play.content, wants))
        })
    };
    assert!(!saves_itself(&play.world, &play.content, true), "nobody goes anywhere");
    assert_eq!(due(&mut play), [[true, true], [false, false], [false, false], [false, false], [true, true]]);
    play.world.destination = None;
    for _ in 0..=15 * 60 * 60 {
        play.step();
    }
    assert_eq!(due(&mut play), [[true, true], [false, false], [false, true], [true, true], [true, true]]);
    play.world.campaign.note_save();
    assert_eq!(due(&mut play)[2], [false, false]);
}

#[test]
fn a_script_can_ask_for_a_save() {
    let mut play = Play::new(Game::K1);
    let guard = play.creature("guard", 1.0);
    play.printed(guard, Code::new().call(Action::DoSinglePlayerAutoSave));
    assert!(play.output.save);
    play.step();
    assert!(!play.output.save);
}
