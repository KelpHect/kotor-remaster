//! A small game for tests: the buttons of the main menu, the movies before it, and three modules with an empty area.

use std::path::{Path, PathBuf};
use std::{env, fs};

use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{ArchiveWriter, Game, ResRef, ResType, RimLayout, made_up};

/// A folder for a test, which is deleted at the end.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(test: &str) -> Self {
        let folder = env::temp_dir().join(format!("ke-engine-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the folder for temporary files is writable");
        Self(folder)
    }

    /// Writes a game into this folder and gives its own one.
    pub fn with_game(&self, game: Game) -> PathBuf {
        let folder = self.0.join(game.to_string());
        write(&folder, game);
        folder
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// How many pictures each movie has. They take 0.4 seconds.
const PICTURES: u32 = 10;

/// Tables without which there is no sound, and a cell of each.
const TABLES: [(&str, &str); 8] = [
    ("soundset.2da", "resref"),
    ("prioritygroups.2da", "priority"),
    ("ambientmusic.2da", "resource"),
    ("ambientsound.2da", "resource"),
    ("guisounds.2da", "soundresref"),
    ("footstepsounds.2da", "rolling"),
    ("surfacemat.2da", "name"),
    ("keymap.2da", "name"),
];

/// Writes the game to a folder.
fn write(folder: &Path, game: Game) {
    let menu = layout(&["BTN_NEWGAME", "BTN_LOADGAME", "BTN_MOVIES", "BTN_OPTIONS", "BTN_EXIT"]);
    let mut files = vec![("mainmenu.gui", menu), ("loadscreen.gui", layout(&[]))];
    files.extend(TABLES.map(|(table, column)| (table, format!("2DA V2.0\n\n{column}\n0 ****\n").into_bytes())));
    made_up::install(folder, game, &files);
    fs::write(folder.join("dialog.tlk"), made_up::talk_table(&[])).expect("the folder is new");
    fs::create_dir(folder.join("movies")).expect("the folder is new");
    for movie in ["leclogo", "biologo", "obsidianent", "legal"] {
        let file = folder.join("movies").join(movie).with_extension("bik");
        fs::write(file, ke_movie::testing::movie(PICTURES)).expect("the folder is new");
    }
    fs::create_dir(folder.join("modules")).expect("the folder is new");
    // Where a new game of K1 begins, and where it goes on. The names of K2 begin with the number of the planet.
    for name in ["end_m01aa", "end_m01ab", "301nar"] {
        fs::write(folder.join("modules").join(name).with_extension("rim"), module(name)).expect("the folder is new");
    }
}

/// A module with an area of its own name in which there is nothing.
fn module(name: &str) -> Vec<u8> {
    let mut area = Struct::new(6);
    area.set("Area_Name", Value::ResRef(name.into()));
    let mut information = Struct::new(u32::MAX);
    information.set("Mod_Area_list", Value::List(vec![area]));
    let empty = || Struct::new(u32::MAX);
    let mut module = ArchiveWriter::new();
    let files = [("module", ResType::IFO, information), (name, ResType::ARE, empty()), (name, ResType::GIT, empty())];
    for (name, kind, root) in files {
        module.add(ResRef::new(name).expect("short"), kind, &Gff::new(*b"GFF ", root).write());
    }
    module.into_rim(RimLayout::Spaced)
}

/// A page with these buttons below each other.
fn layout(buttons: &[&str]) -> Vec<u8> {
    let button = |(row, tag): (i32, &&str)| {
        let mut button = Struct::new(0);
        button.set("CONTROLTYPE", Value::I32(6));
        button.set("ID", Value::I32(row));
        button.set("TAG", Value::String((*tag).into()));
        button.set("EXTENT", place([100, 100 + row * 40, 200, 30]));
        button
    };
    let mut root = Struct::new(u32::MAX);
    root.set("EXTENT", place([0, 0, 640, 480]));
    root.set("CONTROLS", Value::List((0..).zip(buttons).map(button).collect()));
    Gff::new(*b"GUI ", root).write()
}

fn place([left, top, width, height]: [i32; 4]) -> Value {
    let mut place = Struct::new(0);
    for (label, value) in [("LEFT", left), ("TOP", top), ("WIDTH", width), ("HEIGHT", height)] {
        place.set(label, Value::I32(value));
    }
    Value::Struct(place)
}
