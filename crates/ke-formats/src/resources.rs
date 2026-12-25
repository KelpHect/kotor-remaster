use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::base_game::BaseGame;
use crate::checkup::is_shipped;
use crate::folder::Folder;
use crate::install::list;
use crate::{Archive, ArchiveKind, Game, ReadError, ResId, ResRef, ResType, Stream};

/// Everything that is mounted, in the order the game searches it.
///
/// Both games look through five groups, one after the other: loose files, patch archives, RIM files, ERF files, and the
/// base game (K1 0x00407230). In a group, what was mounted last is searched first (K1 0x00406e20).
///
/// A copy costs little and shares the opened files, so the next module can be mounted in a copy and loaded in the
/// background while the game goes on with the old one.
#[derive(Clone, Debug)]
pub struct Resources {
    root: Arc<Path>,
    game: Game,
    /// Where names start: the folder of the install, and over it that of the language, such as `localized/french/`.
    folders: Arc<[String]>,
    groups: [Vec<Mounted>; 5],
}

#[derive(Clone, Copy, Debug)]
enum Group {
    Folders,
    Patches,
    Rims,
    Erfs,
    Base,
}

#[derive(Clone, Debug)]
struct Mounted {
    owner: Owner,
    table: Arc<Table>,
}

/// Why something is mounted. What belongs together is unmounted together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Game,
    Textures,
    Screen,
    Module,
    Mods,
}

/// A screen that brings resources of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    /// The main menu.
    MainMenu,
    /// Character creation.
    CharacterCreation,
}

/// Which of the three texture packs is mounted: the setting `Texture Quality`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureQuality {
    /// `swpc_tex_tpc.erf`, in which most textures have a quarter of the width and height.
    Low,
    /// `swpc_tex_tpb.erf`, in which most have half of both.
    Medium,
    /// `swpc_tex_tpa.erf`.
    #[default]
    High,
}

impl Resources {
    /// What the game mounts when it starts. The names of all files start with one of `folders`.
    pub(crate) fn at_start(root: &Path, game: Game, folders: Vec<String>) -> Result<Self, ReadError> {
        let mut this = Self { root: root.into(), game, folders: folders.into(), groups: Default::default() };
        this.mount(Group::Base, Owner::Game, "chitin.key", Content::Base(BaseGame::open(root)?));
        match game {
            // K1 0x005f8550
            Game::K1 => {
                for folder in ["TempClient", "Override", "ErrorTex", "rims", "ServerVault", "Portraits"] {
                    this.mount_folder(folder, Folder::open)?;
                }
                for folder in ["movies", "streamwaves", "streammusic"] {
                    this.mount_folder(folder, Folder::open)?;
                }
                this.mount_archive(Group::Patches, Owner::Game, "Override/textures.erf")?;
            }
            // K2 0x00788d90. Only there the folders in Override count as well (K2 0x00723220).
            Game::K2 => {
                this.mount_folder("TempClient", Folder::open)?;
                this.mount_folder("Override", Folder::open_with_inner)?;
                for folder in &this.folders.clone()[1..] {
                    this.mount_folder(&format!("{folder}override"), Folder::open)?;
                }
                this.mount_folder("rims", Folder::open)?;
                this.mount_folder("movies", Folder::open)?;
            }
        }
        this.mount_archive(Group::Patches, Owner::Game, "patch.erf")?;
        this.mount_archive(Group::Rims, Owner::Game, "rims/global.rim")?;
        this.set_texture_quality(TextureQuality::default())?;
        Ok(this)
    }

    /// Finds the resource that the game would use.
    pub fn find(&self, id: ResId) -> Option<Resource> {
        self.tables().find_map(|table| Some(Resource { entry: table.position(id)?, table: table.clone() }))
    }

    /// Every resource with this name and type, the one that the game would use first. The others are hidden by it.
    pub fn find_all(&self, id: ResId) -> impl Iterator<Item = Resource> {
        self.tables().filter_map(move |table| Some(Resource { entry: table.position(id)?, table: table.clone() }))
    }

    /// The bytes of the resource that the game would use.
    ///
    /// # Errors
    ///
    /// Fails when there is none, or it can't be read.
    pub fn read(&self, id: ResId) -> Result<Vec<u8>, ReadError> {
        self.find(id).ok_or(ReadError::Missing(id))?.read()
    }

    /// Finds the picture of a texture, which can be a TPC, DDS or TGA file. The type of the result says which.
    ///
    /// The kind of place decides first: a loose file, then one in a RIM, in an ERF, and in the base game. In places of the
    /// same kind TPC comes before DDS and DDS before TGA (K1 0x0070d510 and 0x0070d380, K2 0x0093cde0).
    pub fn find_texture(&self, name: ResRef) -> Option<Resource> {
        let kinds = [ResType::TPC, ResType::DDS, ResType::TGA];
        let found = kinds.into_iter().filter_map(|kind| self.find(ResId::new(name, kind)));
        found.min_by_key(|resource| resource.table.content.texture_rank())
    }

    /// Finds a streamed sound. The games open these by path and never look for them in archives.
    pub fn find_stream(&self, stream: Stream, name: ResRef) -> Option<Resource> {
        let sounds = stream.folder(self.game, name);
        self.folders.iter().rev().find_map(|folder| {
            let place = format!("{folder}{sounds}");
            // MP3 comes first (K1 0x005a4010).
            [ResType::MP3, ResType::WAV].into_iter().find_map(|kind| {
                let id = ResId::new(name, kind);
                let file = Folder::one_file(&self.root.join(&place), id, id.to_string())?;
                Some(Resource {
                    table: Arc::new(Table::new(self.game, place.clone(), Content::Folder(file))),
                    entry: 0,
                })
            })
        })
    }

    /// Every streamed sound that [`Self::find_stream`] finds, by its name. To list the folders once is much quicker than to look
    /// for thousands of names.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn streams(&self, stream: Stream) -> Result<HashMap<ResRef, Resource>, ReadError> {
        let mut found: HashMap<ResRef, Resource> = HashMap::new();
        for folder in &*self.folders {
            let top = format!("{folder}{}", stream.top_folder(self.game));
            for (inner, files) in Folder::open_all(&self.root.join(&top))? {
                let place = if inner.is_empty() { top.clone() } else { format!("{top}/{inner}") };
                let table = Arc::new(Table::new(self.game, place.clone(), Content::Folder(files)));
                for file in Resource::all(&table) {
                    let ResId { name, kind } = file.id();
                    let is_here = place.eq_ignore_ascii_case(&format!("{folder}{}", stream.folder(self.game, name)));
                    // MP3 comes first, but a file in the folder of the language before all others.
                    let is_worse =
                        kind == ResType::WAV && found.get(&name).is_some_and(|other| Arc::ptr_eq(&other.table, &table));
                    if is_here && matches!(kind, ResType::MP3 | ResType::WAV) && !is_worse {
                        found.insert(name, file);
                    }
                }
            }
        }
        Ok(found)
    }

    /// The names of all resources of a type, in alphabetical order.
    pub fn names(&self, kind: ResType) -> Vec<ResRef> {
        let ids = self.tables().flat_map(Resource::all).map(|resource| resource.id());
        let mut names: Vec<ResRef> = ids.filter(|id| id.kind == kind).map(|id| id.name).collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Mounts the archives of a module, in place of those of the module before.
    ///
    /// `saved` is the state of the module from a saved game, if the player has been there.
    ///
    /// # Errors
    ///
    /// Fails when there is no such module or one of its files is damaged. Then nothing changes.
    pub fn mount_module(&mut self, module: ResRef, saved: Option<Archive>) -> Result<(), ReadError> {
        let mut next = self.without(Owner::Module);
        let mut mount = |group, name: String| next.mount_archive(group, Owner::Module, &name);
        // K1 0x004c4150 and 0x004094a0, K2 0x0055fa90 and 0x00715c00.
        if self.game == Game::K1 {
            mount(Group::Erfs, "players.erf".into())?;
        }
        for folder in &*self.folders {
            mount(Group::Erfs, format!("{folder}lips/{module}_loc.mod"))?;
            mount(Group::Erfs, format!("{folder}lips/localization.mod"))?;
        }
        mount(Group::Rims, format!("rims/{module}_a.rim"))?;
        mount(Group::Rims, format!("rims/{module}_adx.rim"))?;
        // A .mod file holds the whole module and replaces the files below.
        let mut whole = false;
        for folder in &*self.folders {
            whole |= mount(Group::Erfs, format!("{folder}modules/{module}.mod"))?;
        }
        if !whole {
            for folder in self.folders.iter().rev() {
                if mount(Group::Rims, format!("{folder}modules/{module}_s.rim"))? {
                    break;
                }
            }
            if self.game == Game::K2 {
                for folder in &*self.folders {
                    mount(Group::Erfs, format!("{folder}modules/{module}_dlg.erf"))?;
                }
            }
        }
        if let Some(saved) = saved {
            let name = saved.path().display().to_string();
            next.mount(Group::Erfs, Owner::Module, &name, Content::Archive(saved));
        } else if !whole {
            let area = format!("modules/{module}.rim");
            let archive = Archive::open(self.root.join(&area))?;
            next.mount(Group::Rims, Owner::Module, &area, Content::Archive(archive));
        }
        *self = next;
        Ok(())
    }

    /// Unmounts the archives of the module.
    pub fn unmount_module(&mut self) {
        self.unmount(Owner::Module);
    }

    /// Mounts the archive of a screen, in place of that of the screen before.
    ///
    /// # Errors
    ///
    /// Fails when the archive is damaged. Then nothing changes.
    pub fn mount_screen(&mut self, screen: Screen) -> Result<(), ReadError> {
        let mut next = self.without(Owner::Screen);
        let name = match screen {
            Screen::MainMenu => "rims/mainmenu.rim",
            Screen::CharacterCreation => "rims/chargen.rim",
        };
        next.mount_archive(Group::Rims, Owner::Screen, name)?;
        *self = next;
        Ok(())
    }

    /// Unmounts the archive of the screen.
    pub fn unmount_screen(&mut self) {
        self.unmount(Owner::Screen);
    }

    /// Mounts the texture pack of a quality and the one of the interface, in place of those before.
    ///
    /// # Errors
    ///
    /// Fails when a pack is damaged. Then nothing changes.
    pub fn set_texture_quality(&mut self, quality: TextureQuality) -> Result<(), ReadError> {
        let mut next = self.without(Owner::Textures);
        // The game takes both names from texpacks.2da, which says the same in K1 and K2 (K1 0x005f14a0).
        let pack = match quality {
            TextureQuality::Low => "TexturePacks/swpc_tex_tpc.erf",
            TextureQuality::Medium => "TexturePacks/swpc_tex_tpb.erf",
            TextureQuality::High => "TexturePacks/swpc_tex_tpa.erf",
        };
        next.mount_archive(Group::Erfs, Owner::Textures, pack)?;
        next.mount_archive(Group::Erfs, Owner::Textures, "TexturePacks/swpc_tex_gui.erf")?;
        *self = next;
        Ok(())
    }

    /// Mounts folders over everything else, the last one on top, in place of those mounted like this before.
    pub(crate) fn mount_over(&mut self, folders: impl IntoIterator<Item = Arc<Table>>) {
        self.unmount(Owner::Mods);
        let folders = folders.into_iter().map(|table| Mounted { owner: Owner::Mods, table });
        folders.for_each(|folder| self.groups[Group::Folders as usize].insert(0, folder));
    }

    /// The folders with loose files, on the disk.
    pub fn loose_folders(&self) -> impl Iterator<Item = &Path> {
        self.tables()
            .filter_map(|table| if let Content::Folder(folder) = &table.content { Some(folder.path()) } else { None })
    }

    /// Lists the folders with loose files again, because files came, went or changed. Archives stay as they were opened.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder. Then nothing changes.
    pub fn reread_folders(&mut self) -> Result<(), ReadError> {
        let mut folders = self.groups[Group::Folders as usize].clone();
        for mounted in &mut folders {
            if let Content::Folder(folder) = &mounted.table.content {
                let again = Content::Folder(folder.reopen()?);
                mounted.table = Arc::new(Table::new(self.game, mounted.table.name.clone(), again));
            }
        }
        self.groups[Group::Folders as usize] = folders;
        Ok(())
    }

    /// The names of all modules, in alphabetical order.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn modules(&self) -> Result<Vec<ResRef>, ReadError> {
        let mut names = BTreeSet::new();
        for folder in &*self.folders {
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

    /// The names of everything that is mounted, in the order it is searched.
    pub fn mounted(&self) -> impl Iterator<Item = &str> {
        self.tables().map(|table| table.name.as_str())
    }

    fn tables(&self) -> impl Iterator<Item = &Arc<Table>> {
        self.groups.iter().flatten().map(|mounted| &mounted.table)
    }

    fn mount(&mut self, group: Group, owner: Owner, name: &str, content: Content) {
        let table = Arc::new(Table::new(self.game, name.into(), content));
        self.groups[group as usize].insert(0, Mounted { owner, table });
    }

    fn unmount(&mut self, owner: Owner) {
        for group in &mut self.groups {
            group.retain(|mounted| mounted.owner != owner);
        }
    }

    /// A copy without the archives of `owner`, to mount others and then take its place.
    fn without(&self, owner: Owner) -> Self {
        let mut copy = self.clone();
        copy.unmount(owner);
        copy
    }

    fn mount_folder(
        &mut self,
        name: &str,
        open: fn(&Path) -> Result<Option<Folder>, ReadError>,
    ) -> Result<(), ReadError> {
        if let Some(folder) = open(&self.root.join(name))? {
            self.mount(Group::Folders, Owner::Game, name, Content::Folder(folder));
        }
        Ok(())
    }

    /// Mounts an archive if there is one, and says whether there is.
    fn mount_archive(&mut self, group: Group, owner: Owner, name: &str) -> Result<bool, ReadError> {
        match Archive::open(self.root.join(name)) {
            Ok(archive) => {
                self.mount(group, owner, name, Content::Archive(archive));
                Ok(true)
            }
            Err(ReadError::File { cause, .. }) if cause.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// An archive or a folder of an install.
#[derive(Debug)]
pub(crate) struct Table {
    game: Game,
    /// Its path in the install.
    name: String,
    content: Content,
}

#[derive(Debug)]
pub(crate) enum Content {
    Folder(Folder),
    Archive(Archive),
    Base(BaseGame),
}

impl Content {
    /// Where [`Resources::find_texture`] looks first.
    fn texture_rank(&self) -> u8 {
        match self {
            Self::Folder(_) => 0,
            Self::Archive(archive) if archive.kind() == ArchiveKind::Rim => 1,
            Self::Archive(_) => 2,
            Self::Base(_) => 3,
        }
    }
}

impl Table {
    pub(crate) fn new(game: Game, name: String, content: Content) -> Self {
        Self { game, name, content }
    }

    fn position(&self, id: ResId) -> Option<u32> {
        match &self.content {
            Content::Folder(folder) => folder.position(id),
            Content::Archive(archive) => archive.position(id),
            Content::Base(base) => base.position(id),
        }
    }

    fn len(&self) -> usize {
        match &self.content {
            Content::Folder(folder) => folder.files.len(),
            Content::Archive(archive) => archive.entries().len(),
            Content::Base(base) => base.entries.len(),
        }
    }
}

/// A resource that was found, and where.
#[derive(Clone, Debug)]
pub struct Resource {
    table: Arc<Table>,
    entry: u32,
}

impl Resource {
    /// Every resource of a table, also those that others of the same name hide.
    pub(crate) fn all(table: &Arc<Table>) -> impl Iterator<Item = Self> + use<> {
        let table = table.clone();
        (0..table.len() as u32).map(move |entry| Self { table: table.clone(), entry })
    }

    /// Its name and type.
    pub fn id(&self) -> ResId {
        match &self.table.content {
            Content::Folder(folder) => folder.files[self.entry as usize].id,
            Content::Archive(archive) => archive.entries()[self.entry as usize].id,
            Content::Base(base) => base.entries[self.entry as usize].id,
        }
    }

    /// Its size in bytes.
    pub fn size(&self) -> u64 {
        match &self.table.content {
            Content::Folder(folder) => folder.files[self.entry as usize].size,
            Content::Archive(archive) => archive.entries()[self.entry as usize].size.into(),
            Content::Base(base) => base.entries[self.entry as usize].size.into(),
        }
    }

    /// The file it lies in, as a path in the install: the loose file itself, or the archive.
    pub fn place(&self) -> Cow<'_, str> {
        match &self.table.content {
            Content::Folder(folder) => format!("{}/{}", self.table.name, folder.files[self.entry as usize].name).into(),
            Content::Archive(_) => self.table.name.as_str().into(),
            Content::Base(base) => base.bif_name(&base.entries[self.entry as usize]).into(),
        }
    }

    /// That file on the disk.
    pub fn file(&self) -> PathBuf {
        match &self.table.content {
            Content::Folder(folder) => folder.path_of(&folder.files[self.entry as usize]),
            Content::Archive(archive) => archive.path().into(),
            Content::Base(base) => base.bif_path(&base.entries[self.entry as usize]).into(),
        }
    }

    /// Whether that file came with the game. The others are from mods.
    pub fn is_shipped(&self) -> bool {
        is_shipped(self.table.game, &self.place())
    }

    /// Its bytes.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't read the file.
    pub fn read(&self) -> Result<Vec<u8>, ReadError> {
        match &self.table.content {
            Content::Folder(folder) => folder.read(&folder.files[self.entry as usize]),
            Content::Archive(archive) => archive.read(&archive.entries()[self.entry as usize]),
            Content::Base(base) => base.read(&base.entries[self.entry as usize]),
        }
    }
}
