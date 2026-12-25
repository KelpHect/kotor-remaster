use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::base_game::{BaseGame, Key};
use crate::folder::Folder;
use crate::resources::{Content, Table};
use crate::{Archive, Game, ReadError, ResId, ResRef, Resource, Resources, Stream, TalkTable};

/// The folder of an installed game. It is only ever read.
#[derive(Clone, Debug)]
pub struct Install {
    root: PathBuf,
    game: Game,
    resources: Resources,
}

impl Install {
    /// Opens the game in the folder `root`.
    ///
    /// # Errors
    ///
    /// Fails when the folder holds neither game, or when one of the files that are always mounted is damaged or missing.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, ReadError> {
        let root = root.into();
        let game = game_in(&root)?.ok_or_else(|| ReadError::NoGame(root.clone()))?;
        Ok(Self { resources: Resources::at_start(&root, game, folders(&root, game)?)?, game, root })
    }

    /// The folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Which of the two games it is.
    pub fn game(&self) -> Game {
        self.game
    }

    /// The resources as they are when the game has started and no module is loaded yet. Mount a module in a copy.
    pub fn resources(&self) -> &Resources {
        &self.resources
    }

    /// Finds a resource that is there without a module.
    pub fn find(&self, id: ResId) -> Option<Resource> {
        self.resources.find(id)
    }

    /// Finds a streamed sound.
    pub fn find_stream(&self, stream: Stream, name: ResRef) -> Option<Resource> {
        self.resources.find_stream(stream, name)
    }

    /// Reads a resource that is there without a module.
    ///
    /// # Errors
    ///
    /// Fails when there is none, or it can't be read.
    pub fn read(&self, id: ResId) -> Result<Vec<u8>, ReadError> {
        self.resources.read(id)
    }

    /// Reads the texts of the game in the language of the install.
    ///
    /// # Errors
    ///
    /// Fails when `dialog.tlk` is missing or damaged.
    pub fn talk_table(&self) -> Result<TalkTable, ReadError> {
        Self::read_talk_table(&self.root, self.game)
    }

    pub(crate) fn read_talk_table(root: &Path, game: Game) -> Result<TalkTable, ReadError> {
        let folders = folders(root, game)?.into_iter().rev().map(|folder| root.join(folder));
        let folder =
            folders.into_iter().find(|folder| folder.join("dialog.tlk").exists()).unwrap_or_else(|| root.into());
        let read = |name| {
            let path = folder.join(name);
            let bytes = fs::read(&path).map_err(|cause| ReadError::File { path: path.clone(), cause })?;
            TalkTable::read(bytes).map_err(|cause| ReadError::Format { path, cause })
        };
        let table = read("dialog.tlk")?;
        match read("dialogF.tlk") {
            Ok(female) => Ok(table.with_female(female)),
            Err(ReadError::File { cause, .. }) if cause.kind() == io::ErrorKind::NotFound => Ok(table),
            Err(error) => Err(error),
        }
    }

    /// The names of all modules, in alphabetical order.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn modules(&self) -> Result<Vec<ResRef>, ReadError> {
        let mut names = BTreeSet::new();
        for folder in folders(&self.root, self.game)? {
            for file in list(&self.root.join(folder).join("modules"))? {
                let name = file.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
                let extension = file.extension().unwrap_or_default().to_ascii_lowercase();
                // A module of RIM files has a second one for its templates and scripts, called `_s`.
                if extension == "mod" || extension == "rim" && !name.ends_with("_s") {
                    names.extend(ResRef::new(&name));
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    /// Every resource of every archive and folder, whether the game would ever use it or not.
    ///
    /// # Errors
    ///
    /// Fails when an archive is damaged.
    pub fn every_resource(&self) -> Result<Vec<Resource>, ReadError> {
        let mut tables = vec![Table::new(self.game, "chitin.key".into(), Content::Base(BaseGame::open(&self.root)?))];
        for name in archives(&self.root, self.game)? {
            let archive = Archive::open(self.root.join(&name))?;
            tables.push(Table::new(self.game, name, Content::Archive(archive)));
        }
        for outer in folders(&self.root, self.game)? {
            for folder in ["Override", "movies", "streammusic", "streamsounds", "streamwaves", "streamvoice"] {
                self.add_folders(&format!("{outer}{folder}"), &mut tables)?;
            }
        }
        Ok(tables.into_iter().map(Arc::new).flat_map(|table| Resource::all(&table)).collect())
    }

    /// Adds a folder and those below it.
    fn add_folders(&self, name: &str, tables: &mut Vec<Table>) -> Result<(), ReadError> {
        let path = self.root.join(name);
        if let Some(folder) = Folder::open(&path)? {
            tables.push(Table::new(self.game, name.into(), Content::Folder(folder)));
            for inner in list(&path)? {
                if inner.is_dir() {
                    self.add_folders(&format!("{name}/{}", file_name(&inner)), tables)?;
                }
            }
        }
        Ok(())
    }
}

/// Which game a folder holds: by its program, or without one by the BIF files that only one of the games has.
pub(crate) fn game_in(root: &Path) -> Result<Option<Game>, ReadError> {
    if root.join("swkotor2.exe").exists() {
        return Ok(Some(Game::K2));
    }
    if root.join("swkotor.exe").exists() {
        return Ok(Some(Game::K1));
    }
    let key = Key::open(root)?;
    let has = |name: &str| key.bifs.iter().any(|bif| bif.name.eq_ignore_ascii_case(name));
    Ok(if has("data/dialogs.bif") { Some(Game::K2) } else { has("data/party.bif").then_some(Game::K1) })
}

/// The archives of an install besides the BIF files, as paths in the install.
pub(crate) fn archives(root: &Path, game: Game) -> Result<Vec<String>, ReadError> {
    let mut archives = Vec::new();
    for outer in folders(root, game)? {
        for folder in ["", "Override/", "rims/", "modules/", "lips/", "TexturePacks/"] {
            for file in list(&root.join(&outer).join(folder))? {
                let extension = file.extension().unwrap_or_default().to_ascii_lowercase();
                if ["erf", "mod", "rim", "hak"].iter().any(|kind| extension == *kind) {
                    archives.push(format!("{outer}{folder}{}", file_name(&file)));
                }
            }
        }
    }
    Ok(archives)
}

/// Where the files of a game lie: in the folder of the install, whose name is empty here, and in K2 also in the folder of
/// a language, such as `localized/french/`. The last one is searched first.
///
/// K2 asks Steam for the language (K2 0x00407260). Steam installs the folder of that language only, so it is the one that
/// is there.
fn folders(root: &Path, game: Game) -> Result<Vec<String>, ReadError> {
    let mut folders = vec![String::new()];
    if game == Game::K2 {
        let language = list(&root.join("localized"))?.into_iter().find(|path| path.is_dir());
        folders.extend(language.map(|path| format!("localized/{}/", file_name(&path))));
    }
    Ok(folders)
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What lies in a folder. Nothing when it doesn't exist.
pub(crate) fn list(path: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let entries = || fs::read_dir(path)?.map(|entry| Ok(entry?.path())).collect::<io::Result<Vec<_>>>();
    match entries() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result.map_err(|cause| ReadError::File { path: path.into(), cause }),
    }
}
