use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use std::{env, fmt};

use ke_assets::{Assets, Layer, Layers, Options};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, Install, ReadError, ResId, ResRef, ResType, Screen, TalkTable};
use ke_game::Lengths;
use ke_game::save::Saves;
use ke_jobs::Background;
use ke_platform::FolderWatch;
use ke_play::Files;
use ke_render::surfaces::SurfaceBook;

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
    /// Our own content for the Remaster. Without it there is only the look that the game always had.
    pub own: Option<OwnContent>,
    /// Loads what somebody changes in the game's folder.
    _watch: Option<FolderWatch>,
}

/// What the Remaster has besides the files of the games.
#[derive(Debug)]
pub struct OwnContent {
    /// The folder `content` of the repository, or its copy beside the program.
    folder: PathBuf,
    pub surfaces: SurfaceBook,
}

/// The files of the screens, all of them in memory: no screen waits for the disk.
pub struct InterfaceFiles {
    layouts: HashMap<ResRef, Vec<u8>>,
    tables: HashMap<ResRef, Vec<u8>>,
    pub pictures: Catalogue,
}

/// How many bytes textures and models may take before those are dropped that nobody shows any more.
const BUDGET: u64 = 2 << 30;

/// How many bytes the folder with converted textures and models may take. K1 and K2 take 3 GB together, so there is as much
/// again for mods.
const STORE_BUDGET: u64 = 6 << 30;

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
        let options = Options { store: Some(folders.assets()), store_budget: STORE_BUDGET, budget: BUDGET };
        let mut movies: Vec<String> =
            resources.names(ResType::BIK).into_iter().map(|name| name.as_str().to_owned()).collect();
        movies.sort_unstable();
        let lengths = Arc::new(Lengths::read(&resources)?);
        let own = OwnContent::find(&env::current_exe().unwrap_or_default());
        let mut layers = Layers::new(resources);
        // It covers no picture and no model of the games, so they still look as they always did without the Remaster.
        if let Some(own) = &own {
            layers = layers.with_folder(Layer::Remaster, &own.folder)?;
        }
        let assets = Assets::new(layers, workers, &options);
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
            own,
            install,
        })
    }

    pub fn game(&self) -> Game {
        self.install.game()
    }
}

impl OwnContent {
    /// The folder of AMD's upscaler: beside the content, or where `cargo xtask fsr` puts it in a checkout. It may be missing.
    pub fn fsr(&self) -> PathBuf {
        let beside = self.folder.with_file_name("fsr");
        if beside.is_dir() { beside } else { self.folder.with_file_name(".cache").join("fsr") }
    }

    /// Looks for the folder beside the program, and in a checkout above it.
    fn find(program: &Path) -> Option<Self> {
        let folders = program.ancestors().skip(1).map(|folder| folder.join("content"));
        let Some(folder) = folders.into_iter().find(|folder| folder.join("surfaces").is_dir()) else {
            ke_log::warn!("there is no folder `content`, so there is no Remaster");
            return None;
        };
        match SurfaceBook::read(&folder.join("surfaces")) {
            Ok(surfaces) => Some(Self { folder, surfaces }),
            Err(error) => {
                ke_log::error!("there is no Remaster: {error}");
                None
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_in_a_checkout_finds_our_own_content() {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let own = OwnContent::find(&checkout.join("target/release/ke-engine.exe")).expect("the folder is there");
        assert!(!own.surfaces.listed().is_empty());
        assert!(OwnContent::find(Path::new("K:/nowhere/ke-engine.exe")).is_none());
    }
}
