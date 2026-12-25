use std::borrow::Cow;
use std::io;
use std::path::Path;
use std::sync::Arc;

use crate::base_game::BaseGame;
use crate::folder::Folder;
use crate::{Archive, Game, ReadError, ResId, ResRef, ResType};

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
    /// `swpc_tex_tpc.erf`, a quarter of the width and height.
    Low,
    /// `swpc_tex_tpb.erf`, half the width and height.
    Medium,
    /// `swpc_tex_tpa.erf`.
    #[default]
    High,
}

impl Resources {
    /// What the game mounts when it starts (K1 0x005f8550).
    pub(crate) fn at_start(root: &Path, game: Game) -> Result<Self, ReadError> {
        let mut this = Self { root: root.into(), game, groups: Default::default() };
        for folder in ["TempClient", "Override", "ErrorTex", "rims", "ServerVault", "Portraits"] {
            this.mount_folder(folder)?;
        }
        this.mount(Group::Base, Owner::Game, "chitin.key", Content::Base(BaseGame::open(root)?));
        this.mount_archive(Group::Patches, Owner::Game, "Override/textures.erf")?;
        this.mount_archive(Group::Patches, Owner::Game, "patch.erf")?;
        for folder in ["movies", "streamwaves", "streammusic"] {
            this.mount_folder(folder)?;
        }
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
        let mut next = self.clone();
        next.unmount(Owner::Module);
        // K1 0x004c4150 mounts the first three, 0x004094a0 the others.
        next.mount_archive(Group::Erfs, Owner::Module, "players.erf")?;
        next.mount_archive(Group::Erfs, Owner::Module, &format!("lips/{module}_loc.mod"))?;
        next.mount_archive(Group::Erfs, Owner::Module, "lips/localization.mod")?;
        next.mount_archive(Group::Rims, Owner::Module, &format!("rims/{module}_a.rim"))?;
        next.mount_archive(Group::Rims, Owner::Module, &format!("rims/{module}_adx.rim"))?;
        if self.game == Game::K2 {
            next.mount_archive(Group::Erfs, Owner::Module, &format!("modules/{module}_dlg.erf"))?;
        }
        // A .mod file holds the whole module and replaces both RIM files.
        let whole = next.mount_archive(Group::Erfs, Owner::Module, &format!("modules/{module}.mod"))?;
        if !whole {
            next.mount_archive(Group::Rims, Owner::Module, &format!("modules/{module}_s.rim"))?;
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
    /// Fails when the archive is damaged.
    pub fn mount_screen(&mut self, screen: Screen) -> Result<(), ReadError> {
        self.unmount(Owner::Screen);
        let name = match screen {
            Screen::MainMenu => "rims/mainmenu.rim",
            Screen::CharacterCreation => "rims/chargen.rim",
        };
        self.mount_archive(Group::Rims, Owner::Screen, name).map(|_| ())
    }

    /// Unmounts the archive of the screen.
    pub fn unmount_screen(&mut self) {
        self.unmount(Owner::Screen);
    }

    /// Mounts the texture pack of a quality and the one of the interface, in place of those before.
    ///
    /// # Errors
    ///
    /// Fails when a pack is damaged.
    pub fn set_texture_quality(&mut self, quality: TextureQuality) -> Result<(), ReadError> {
        self.unmount(Owner::Textures);
        // The game takes both names from texpacks.2da, which says the same in K1 and K2 (K1 0x005f14a0).
        let pack = match quality {
            TextureQuality::Low => "TexturePacks/swpc_tex_tpc.erf",
            TextureQuality::Medium => "TexturePacks/swpc_tex_tpb.erf",
            TextureQuality::High => "TexturePacks/swpc_tex_tpa.erf",
        };
        self.mount_archive(Group::Erfs, Owner::Textures, pack)?;
        self.mount_archive(Group::Erfs, Owner::Textures, "TexturePacks/swpc_tex_gui.erf").map(|_| ())
    }

    /// The names of everything that is mounted, in the order it is searched.
    pub fn mounted(&self) -> impl Iterator<Item = &str> {
        self.tables().map(|table| table.name.as_str())
    }

    fn tables(&self) -> impl Iterator<Item = &Arc<Table>> {
        self.groups.iter().flatten().map(|mounted| &mounted.table)
    }

    fn mount(&mut self, group: Group, owner: Owner, name: &str, content: Content) {
        let table = Arc::new(Table { name: name.into(), content });
        self.groups[group as usize].insert(0, Mounted { owner, table });
    }

    fn unmount(&mut self, owner: Owner) {
        for group in &mut self.groups {
            group.retain(|mounted| mounted.owner != owner);
        }
    }

    fn mount_folder(&mut self, name: &str) -> Result<(), ReadError> {
        if let Some(folder) = Folder::open(&self.root.join(name))? {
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

impl Table {
    pub(crate) fn new(name: String, content: Content) -> Self {
        Self { name, content }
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
