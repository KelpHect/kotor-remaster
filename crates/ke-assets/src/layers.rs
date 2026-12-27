use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use ke_formats::gltf::Gltf;
use ke_formats::{ReadError, ResId, ResRef, ResType, Resource, Resources};
use ke_reflect::Reflect;

/// Where content comes from. A layer covers those before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum Layer {
    /// The files that came with the game.
    Game,
    /// Files that others have added to the game, in the places where the original looks for them.
    Mods,
    /// The remaster's own content.
    Remaster,
    /// What the player has chosen.
    Settings,
}

/// All places that hold content, in the order they are searched.
///
/// The game and its mods are searched as the original does it. Folders of ours lie over them: a file there covers every
/// file of the same name and type below, wherever it lies in the folder. Classic is drawn without such folders.
///
/// A copy costs little, so the next module can be mounted in a copy while the game goes on with the old one.
#[derive(Clone, Debug)]
pub struct Layers {
    game: Resources,
    /// The one that covers the others comes first.
    folders: Vec<Arc<Folder>>,
    /// Pictures that are no files of their own, by their names.
    pictures: Arc<BTreeMap<Box<str>, Arc<[u8]>>>,
}

/// A folder of ours with all its files.
#[derive(Debug)]
struct Folder {
    layer: Layer,
    path: PathBuf,
    files: BTreeMap<(ResType, Box<str>), OwnFile>,
}

#[derive(Debug)]
struct OwnFile {
    path: PathBuf,
    size: u64,
}

/// A file that was found.
#[derive(Clone, Debug)]
pub struct Found {
    kind: ResType,
    source: Source,
}

#[derive(Clone, Debug)]
enum Source {
    Game(Resource),
    Own(Arc<Folder>, Box<str>),
    Picture(Arc<[u8]>),
    /// A picture inside a model of ours, by its number there.
    Inside(Arc<Folder>, Box<str>, usize),
}

/// The types a picture can have, the one the games prefer first (K1 0x0070d510).
pub(crate) const PICTURES: [ResType; 3] = [ResType::TPC, ResType::DDS, ResType::TGA];

impl Layers {
    /// The game and its mods alone, with what is mounted now.
    pub fn new(game: Resources) -> Self {
        Self { game, folders: Vec::new(), pictures: Arc::default() }
    }

    /// Adds a folder of ours over all that is there. A folder that doesn't exist is empty.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list the folder.
    pub fn with_folder(mut self, layer: Layer, path: impl Into<PathBuf>) -> Result<Self, ReadError> {
        self.folders.insert(0, Arc::new(Folder::open(layer, path.into())?));
        Ok(self)
    }

    /// The game and its mods.
    pub fn game(&self) -> &Resources {
        &self.game
    }

    /// Takes these files of the game in place of those before, such as with another module.
    pub fn set_game(&mut self, game: Resources) {
        self.game = game;
    }

    /// Adds a picture that is no file of its own, such as that of a saved game: a TGA. It covers all others with this name.
    pub fn add_picture(&mut self, name: &str, picture: impl Into<Arc<[u8]>>) {
        Arc::make_mut(&mut self.pictures).insert(name.to_ascii_lowercase().into(), picture.into());
    }

    /// The same places after looking again for loose files, because some came, went or changed.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn reread(&self) -> Result<Self, ReadError> {
        let mut game = self.game.clone();
        game.reread_folders()?;
        let again = |folder: &Arc<Folder>| Folder::open(folder.layer, folder.path.clone()).map(Arc::new);
        let folders = self.folders.iter().map(again).collect::<Result<_, _>>()?;
        Ok(Self { game, folders, pictures: self.pictures.clone() })
    }

    /// The folders with loose files, on the disk.
    pub fn loose_folders(&self) -> Vec<PathBuf> {
        let own = self.folders.iter().map(|folder| folder.path.clone());
        own.chain(self.game.loose_folders().map(Path::to_owned)).collect()
    }

    /// The file with this name and type that counts. The name has no capitals.
    pub fn find(&self, name: &str, kind: ResType) -> Option<Found> {
        self.own(name, kind).next().or_else(|| {
            let resource = self.game.find(ResId::new(ResRef::new(name)?, kind))?;
            Some(Found { kind, source: Source::Game(resource) })
        })
    }

    /// Every file with this name and type. The first counts, and it hides the others.
    pub fn find_all(&self, name: &str, kind: ResType) -> Vec<Found> {
        let game = ResRef::new(name).into_iter().flat_map(|name| self.game.find_all(ResId::new(name, kind)));
        self.own(name, kind).chain(game.map(|resource| Found { kind, source: Source::Game(resource) })).collect()
    }

    /// The picture of a texture: a TPC, DDS or TGA file.
    pub fn find_texture(&self, name: &str) -> Option<Found> {
        if let Some(picture) = self.pictures.get(name) {
            return Some(Found { kind: ResType::TGA, source: Source::Picture(picture.clone()) });
        }
        let own = |folder: &Arc<Folder>| PICTURES.into_iter().find_map(|kind| Found::own(folder, name, kind));
        self.folders.iter().find_map(own).or_else(|| {
            let resource = self.game.find_texture(ResRef::new(name)?)?;
            Some(Found { kind: resource.id().kind, source: Source::Game(resource) })
        })
    }

    /// A model of ours: `name.glb` in one of our folders. The games have no such files, so none of theirs is ever covered.
    pub fn find_ours(&self, name: &str) -> Option<Found> {
        self.own(name, ResType::GLB).next()
    }

    /// The picture in a model of ours that [`Model::picture_name`](crate::Model::picture_name) names.
    pub(crate) fn find_our_picture(&self, name: &str) -> Option<Found> {
        let (model, number) = name.strip_prefix(crate::Model::OURS)?.split_once('#')?;
        let Source::Own(folder, model) = self.find_ours(model)?.source else { return None };
        Some(Found { kind: ResType::PNG, source: Source::Inside(folder, model, number.parse().ok()?) })
    }

    /// The file that says how the texture `name` with this picture is used, unless the picture says it itself.
    ///
    /// In the games that is the TXI file with the name of the texture. A picture of ours without such a file beside it is
    /// used like the picture it covers.
    pub(crate) fn find_settings(&self, name: &str, picture: &Found) -> Option<Found> {
        if picture.kind == ResType::TPC {
            return None;
        }
        let Source::Own(folder, _) = &picture.source else { return self.find_in_game(name, ResType::TXI) };
        if let Some(beside) = Found::own(folder, name, ResType::TXI) {
            return Some(beside);
        }
        let covering = self.folders.iter().position(|other| Arc::ptr_eq(other, folder))?;
        let folders = self.folders[covering + 1..].to_vec();
        let below = Self { game: self.game.clone(), folders, pictures: Arc::default() };
        let covered = below.find_texture(name)?;
        if covered.kind == ResType::TPC { Some(covered) } else { below.find_settings(name, &covered) }
    }

    /// The text of a file of ours that is of no type the games know, by its place in the folder, such as
    /// `water/m26ac.json`.
    pub fn text(&self, place: &str) -> Option<String> {
        fs::read_to_string(self.file(place)?).ok()
    }

    /// That file on the disk.
    pub fn file(&self, place: &str) -> Option<PathBuf> {
        self.folders.iter().map(|folder| folder.path.join(place)).find(|file| file.is_file())
    }

    /// The names of all files of a type, in alphabetical order.
    pub fn names(&self, kind: ResType) -> BTreeSet<Box<str>> {
        let own = self.folders.iter().flat_map(|folder| folder.files.keys());
        let own = own.filter(|(file_kind, _)| *file_kind == kind).map(|(_, name)| name.clone());
        own.chain(self.game.names(kind).into_iter().map(|name| name.as_str().into())).collect()
    }

    /// The names of all textures, in alphabetical order.
    pub fn textures(&self) -> BTreeSet<Box<str>> {
        PICTURES.into_iter().flat_map(|kind| self.names(kind)).collect()
    }

    fn own<'a>(&'a self, name: &'a str, kind: ResType) -> impl Iterator<Item = Found> + 'a {
        self.folders.iter().filter_map(move |folder| Found::own(folder, name, kind))
    }

    fn find_in_game(&self, name: &str, kind: ResType) -> Option<Found> {
        let resource = self.game.find(ResId::new(ResRef::new(name)?, kind))?;
        Some(Found { kind, source: Source::Game(resource) })
    }
}

impl Folder {
    fn open(layer: Layer, path: PathBuf) -> Result<Self, ReadError> {
        let mut files = BTreeMap::new();
        let mut open = vec![path.clone()];
        while let Some(folder) = open.pop() {
            let failed = |cause| ReadError::File { path: folder.clone(), cause };
            let list = match fs::read_dir(&folder) {
                Ok(list) => list,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(failed(error)),
            };
            for entry in list {
                let entry = entry.map_err(failed)?;
                let details = entry.metadata().map_err(failed)?;
                if details.is_dir() {
                    open.push(entry.path());
                } else if let Some(id) = name_and_kind(&entry.path()) {
                    let file = OwnFile { path: entry.path(), size: details.len() };
                    if let Some(other) = files.insert(id, file) {
                        let (one, other) = (entry.path(), other.path);
                        ke_log::warn!("{} is called the same as {} and covers it", one.display(), other.display());
                    }
                }
            }
        }
        Ok(Self { layer, path, files })
    }
}

/// The name in small letters and the type of a file, if it is content.
fn name_and_kind(path: &Path) -> Option<(ResType, Box<str>)> {
    let kind = ResType::from_extension(path.extension().and_then(OsStr::to_str)?)?;
    Some((kind, path.file_stem()?.to_str()?.to_ascii_lowercase().into()))
}

impl Found {
    fn own(folder: &Arc<Folder>, name: &str, kind: ResType) -> Option<Self> {
        let key = (kind, Box::from(name));
        folder.files.contains_key(&key).then(|| Self { kind, source: Source::Own(folder.clone(), key.1) })
    }

    /// The layer it lies in.
    pub fn layer(&self) -> Layer {
        match &self.source {
            Source::Game(resource) if resource.is_shipped() => Layer::Game,
            Source::Game(_) => Layer::Mods,
            Source::Own(folder, _) | Source::Inside(folder, ..) => folder.layer,
            Source::Picture(_) => Layer::Remaster,
        }
    }

    /// Whether it lies on the disk, by itself or in an archive.
    pub(crate) fn is_file(&self) -> bool {
        !matches!(self.source, Source::Picture(_))
    }

    /// Its type.
    pub fn kind(&self) -> ResType {
        self.kind
    }

    /// Its size in bytes, when its folder or archive was opened.
    pub fn size(&self) -> u64 {
        match &self.source {
            Source::Game(resource) => resource.size(),
            Source::Own(folder, name) => folder.files[&(self.kind, name.clone())].size,
            Source::Inside(folder, name, _) => folder.files[&(ResType::GLB, name.clone())].size,
            Source::Picture(bytes) => bytes.len() as u64,
        }
    }

    /// The file it lies in, as a path in the game's folder or in ours: the loose file itself, or the archive.
    pub fn place(&self) -> Cow<'_, str> {
        match &self.source {
            Source::Game(resource) => resource.place(),
            Source::Own(folder, _) | Source::Inside(folder, ..) => {
                let path = self.path();
                let inner = path.strip_prefix(&folder.path).unwrap_or(&path);
                inner.to_string_lossy().replace('\\', "/").into()
            }
            Source::Picture(_) => "the program".into(),
        }
    }

    /// That file on the disk. Empty for a picture that is none.
    pub fn path(&self) -> PathBuf {
        match &self.source {
            Source::Game(resource) => resource.file(),
            Source::Own(folder, name) => folder.files[&(self.kind, name.clone())].path.clone(),
            Source::Inside(folder, name, _) => folder.files[&(ResType::GLB, name.clone())].path.clone(),
            Source::Picture(_) => PathBuf::new(),
        }
    }

    /// Its bytes.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't read the file.
    pub fn read(&self) -> Result<Vec<u8>, ReadError> {
        match &self.source {
            Source::Game(resource) => resource.read(),
            Source::Own(..) => {
                let path = self.path();
                fs::read(&path).map_err(|cause| ReadError::File { path, cause })
            }
            Source::Inside(_, _, number) => {
                let path = self.path();
                let file = fs::read(&path).map_err(|cause| ReadError::File { path: path.clone(), cause })?;
                let picture = Gltf::picture(&file, *number).map(<[u8]>::to_vec);
                picture.map_err(|cause| ReadError::Format { path, cause })
            }
            Source::Picture(bytes) => Ok(bytes.to_vec()),
        }
    }
}
