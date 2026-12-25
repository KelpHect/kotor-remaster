use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use ke_assets::{Assets, Layers, Options};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, Install, ReadError, ResId, ResRef, ResType, Screen, TalkTable};
use ke_game::Lengths;
use ke_game::save::Saves;
use ke_jobs::Background;
use ke_platform::FolderWatch;
use ke_play::Files;

use crate::catalogue::Catalogue;
use crate::cursors::Cursors;
use crate::folders::Folders;

/// An installed game that is open, with everything that the whole program needs of its files.
pub struct OpenGame {
    pub install: Install,
    pub texts: Arc<TalkTable>,
    /// How long recorded lines and movies are.
    pub lengths: Arc<Lengths>,
    pub assets: Assets,
    pub sounds: ke_audio::Tables,
    pub interface: InterfaceFiles,
    /// The movies that are there, by their names.
    pub movies: Vec<String>,
    pub saves: Saves,
    pub cursors: Cursors,
    /// Loads what somebody changes in the game's folder.
    _watch: Option<FolderWatch>,
}

/// The files of the screens, all of them in memory: no screen waits for the disk.
pub struct InterfaceFiles {
    layouts: HashMap<ResRef, Vec<u8>>,
    tables: HashMap<ResRef, Vec<u8>>,
    pub pictures: Catalogue,
}

/// How many bytes textures and models may take before those are dropped that nobody shows any more.
const BUDGET: u64 = 2 << 30;

impl OpenGame {
    /// The files for a running game.
    pub fn files(&self) -> Files {
        Files::of_open_game(self.install.clone(), self.texts.clone(), self.lengths.clone())
    }

    /// Reads what the program always needs. It takes a moment, so it is done in the background.
    pub fn open(install: Install, folders: &Folders, workers: &Background) -> Result<Self, ReadError> {
        let start = Instant::now();
        let texts = Arc::new(install.talk_table()?);
        let mut resources = install.resources().clone();
        resources.mount_screen(Screen::MainMenu)?;
        let read = |kind| -> Result<HashMap<ResRef, Vec<u8>>, ReadError> {
            resources.names(kind).into_iter().map(|name| Ok((name, resources.read(ResId::new(name, kind))?))).collect()
        };
        let (layouts, tables) = (read(ResType::GUI)?, read(ResType::TWO_DA)?);
        let pictures = Catalogue::load(&resources, &named_in(&layouts), &folders.catalogue(install.game()));
        let sounds = ke_audio::Tables::read(&resources, install.game(), &texts)?;
        let options = Options { store: Some(folders.assets()), budget: BUDGET };
        let mut movies: Vec<String> =
            resources.names(ResType::BIK).into_iter().map(|name| name.as_str().to_owned()).collect();
        movies.sort_unstable();
        let lengths = Arc::new(Lengths::read(&resources)?);
        let assets = Assets::new(Layers::new(resources), workers, &options);
        let watch = assets.watch();
        ke_log::info!("{} is open after {:.2} s", install.game(), start.elapsed().as_secs_f32());
        Ok(Self {
            _watch: watch
                .inspect_err(|error| ke_log::warn!("changed files are only seen after a restart: {error}"))
                .ok(),
            texts,
            lengths,
            assets,
            saves: Saves::new(folders.saves(install.game())),
            cursors: Cursors::read(install.resources()),
            sounds,
            interface: InterfaceFiles { layouts, tables, pictures },
            movies,
            install,
        })
    }

    pub fn game(&self) -> Game {
        self.install.game()
    }
}

impl InterfaceFiles {
    pub fn layout(&self, name: ResRef) -> Option<Struct> {
        match Gff::read(self.layouts.get(&name)?) {
            Ok(file) => Some(file.root),
            Err(error) => {
                ke_log::error!("the layout {name}: {error}");
                None
            }
        }
    }

    /// The file of a table.
    pub fn table(&self, name: ResRef) -> Option<&[u8]> {
        self.tables.get(&name).map(Vec::as_slice)
    }
}

/// Every name of a resource in some layouts. Most of them are pictures.
fn named_in(layouts: &HashMap<ResRef, Vec<u8>>) -> BTreeSet<ResRef> {
    fn collect(from: &Struct, names: &mut BTreeSet<ResRef>) {
        for field in &from.fields {
            match &field.value {
                Value::ResRef(name) => names.extend(ResRef::from_bytes(name)),
                Value::Struct(inner) => collect(inner, names),
                Value::List(list) => list.iter().for_each(|inner| collect(inner, names)),
                _ => {}
            }
        }
    }
    let mut names = BTreeSet::new();
    layouts.values().filter_map(|file| Gff::read(file).ok()).for_each(|file| collect(&file.root, &mut names));
    names
}

impl fmt::Debug for OpenGame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OpenGame({})", self.install.root().display())
    }
}
