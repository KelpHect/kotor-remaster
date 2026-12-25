use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

use ke_formats::area::{Are, Git};
use ke_formats::dlg::Dlg;
use ke_formats::gff::{Gender, Gff, LocString};
use ke_formats::ifo::Ifo;
use ke_formats::model::{ClipList, Model, place_at_rest};
use ke_formats::objects::{Source, Utc, Utd, Ute, Uti, Utm, Utp, Uts, Utt};
use ke_formats::{
    CodePage, FormatError, Game, Jrl, Ltr, Lyt, Pth, ReadError, ResId, ResRef, ResType, Resources, TalkTable, TwoDa,
    Walkmesh,
};
use ke_frame::Words;
use ke_math::Vec3;
use ke_rules::{Bodies, Rules};
use ke_script::{Program, Text};

use crate::animation::{Models, Rows, hands};
use crate::appearance::Looks;
use crate::lengths::Lengths;
use crate::minigame::ride;
use crate::module;
use crate::movement::{Ground, Shapes, Surfaces};
use crate::object::Meshes;

/// Everything a step may need to know from the files of the game.
///
/// All of it is in memory before the step that needs it: a module brings its own files, and the general ones stay. A
/// file is decoded when something first asks for it, which depends on nothing but its bytes. A step never waits for the
/// disk, so the speed of a disk never changes a result.
pub struct Content {
    game: Game,
    ride: ride::Files,
    entries: BTreeMap<ResId, Entry>,
    texts: Option<Arc<TalkTable>>,
    lengths: Arc<Lengths>,
    rules: OnceLock<Option<Rules>>,
    bodies: OnceLock<Bodies>,
    ground: OnceLock<Option<Ground>>,
    meshes: OnceLock<Meshes>,
    looks: OnceLock<Looks>,
    animations: OnceLock<Rows>,
    models: Models,
    /// The models that move the cameras of cutscenes.
    cameras: BTreeMap<ResRef, Arc<Model>>,
    /// Where a camera looks that shows a model. No clip moves this place.
    camera_hooks: BTreeMap<ResRef, Vec3>,
    shapes: OnceLock<Shapes>,
    /// The names of all textures.
    textures: BTreeSet<ResRef>,
    /// The names of all modules. Without any, nobody knows them.
    modules: BTreeSet<ResRef>,
}

struct Entry {
    bytes: Arc<[u8]>,
    /// The decoded form, or nothing when the file is damaged.
    decoded: OnceLock<Option<Box<dyn Any + Send + Sync>>>,
}

/// A type that is decoded from a file of the game.
///
/// To let the simulation use a new type of content, implement this for it and add its files to [`Content::KINDS`].
pub trait Resource: Send + Sync + Sized + 'static {
    /// Decodes a file. Its texts are in the code page `page`.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged.
    fn read(id: ResId, file: &[u8], page: CodePage) -> Result<Self, FormatError>;
}

impl Resource for Arc<Program> {
    fn read(id: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Program::read(id.name, file)
    }
}

impl Resource for Ltr {
    fn read(_: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Self::read(file)
    }
}

impl Resource for Lyt {
    fn read(_: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Self::read(file)
    }
}

impl Resource for Pth {
    fn read(_: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Gff::read(file).map(|file| Self::read(&file.root))
    }
}

impl Resource for Arc<Walkmesh> {
    fn read(_: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Walkmesh::read(file).map(Self::new)
    }
}

impl Resource for TwoDa {
    fn read(_: ResId, file: &[u8], _: CodePage) -> Result<Self, FormatError> {
        Self::read(file)
    }
}

/// The views of GFF files.
macro_rules! views {
    ($($view:ty)+) => {
        $(
            impl Resource for $view {
                fn read(_: ResId, file: &[u8], page: CodePage) -> Result<Self, FormatError> {
                    Gff::read(file).map(|file| Self::read(&file.root, page))
                }
            }
        )+
    };
}

views! { Are Dlg Git Ifo Jrl Utc Utd Ute Uti Utm Utp Uts Utt }

/// What a template describes.
pub trait Template: Resource {
    /// The type of its files.
    const KIND: ResType;
}

macro_rules! templates {
    ($($view:ident $kind:ident)+) => {
        $(
            impl Template for $view {
                const KIND: ResType = ResType::$kind;
            }
        )+
    };
}

templates! { Utc UTC Utd UTD Ute UTE Uti UTI Utm UTM Utp UTP Uts UTS Utt UTT }

impl Content {
    /// The types of files that the simulation uses.
    const KINDS: [ResType; 19] = [
        ResType::NCS,
        ResType::DLG,
        ResType::DWK,
        ResType::TWO_DA,
        ResType::IFO,
        ResType::ARE,
        ResType::GIT,
        ResType::UTC,
        ResType::UTD,
        ResType::UTE,
        ResType::UTI,
        ResType::UTM,
        ResType::UTP,
        ResType::UTS,
        ResType::UTT,
        ResType::UTW,
        ResType::PWK,
        ResType::JRL,
        ResType::LTR,
    ];

    /// Content of a game that has nothing in it yet.
    pub fn new(game: Game) -> Self {
        Self {
            game,
            ride: ride::Files::default(),
            entries: BTreeMap::new(),
            texts: None,
            lengths: Arc::default(),
            rules: OnceLock::new(),
            bodies: OnceLock::new(),
            ground: OnceLock::new(),
            meshes: OnceLock::new(),
            looks: OnceLock::new(),
            animations: OnceLock::new(),
            models: Models::default(),
            cameras: BTreeMap::new(),
            camera_hooks: BTreeMap::new(),
            shapes: OnceLock::new(),
            textures: BTreeSet::new(),
            modules: BTreeSet::new(),
        }
    }

    /// Reads all files that the simulation uses from an install in which a module is mounted. This is the slow part of
    /// loading. It needs no world and can run on any thread. The texts are the same for all modules, and so are the lengths
    /// that [`Self::with_lengths`] adds.
    ///
    /// # Errors
    ///
    /// Fails when an archive can't be read.
    pub fn read(game: Game, texts: Arc<TalkTable>, resources: &Resources) -> Result<Self, ReadError> {
        let mut content = Self { texts: Some(texts), ..Self::new(game) };
        for kind in Self::KINDS {
            for name in resources.names(kind) {
                let id = ResId::new(name, kind);
                content.add(id, resources.read(id)?);
            }
        }
        content.modules = resources.modules()?.into_iter().collect();
        content.read_ground(resources)?;
        content.read_models(resources)?;
        content.ride = ride::Files::read(&content, resources)?;
        Ok(content)
    }

    /// Reads what the models say about their clips that creatures, doors, placeables and lightsabers can have, and those
    /// that lend clips to the actors of conversations. A script can make any of them, or change the looks of somebody.
    fn read_models(&mut self, resources: &Resources) -> Result<(), ReadError> {
        self.textures = [ResType::TPC, ResType::TGA].into_iter().flat_map(|kind| resources.names(kind)).collect();
        let is_there = |model| resources.find(ResId::new(model, ResType::MDL)).is_some();
        let weapons = self.rules().map(|rules| hands::models(rules, is_there)).unwrap_or_default();
        let stunts = self.read_cameras(resources)?;
        let mut open: Vec<ResRef> = self.looks().models().chain(weapons).chain(stunts).collect();
        while let Some(model) = open.pop() {
            let id = ResId::new(model, ResType::MDL);
            if self.models.contains(model) || resources.find(id).is_none() {
                continue;
            }
            let file = resources.read(id)?;
            match ClipList::read(&file).and_then(|clips| Ok((clips, place_at_rest(&file, "camerahook")?))) {
                Ok((clips, hook)) => {
                    open.extend(clips.supermodel);
                    self.models.insert(model, clips);
                    self.camera_hooks.extend(hook.map(|hook| (model, hook)));
                }
                Err(error) => ke_log::error!("{id}: {error}"),
            }
        }
        Ok(())
    }

    /// Reads the models with the cameras of all conversations. Gives back the models that lend clips to their actors.
    fn read_cameras(&mut self, resources: &Resources) -> Result<Vec<ResRef>, ReadError> {
        let mut stunts = Vec::new();
        for (id, entry) in self.entries.iter().filter(|(id, _)| id.kind == ResType::DLG) {
            // The whole file takes ten times as long, and K2 has 14 MB of them.
            let fields = match Gff::read_fields(&entry.bytes, &["CameraModel", "StuntList"]) {
                Ok(fields) => fields,
                Err(error) => {
                    ke_log::error!("{id}: {error}");
                    continue;
                }
            };
            stunts.extend(fields.list("StuntList").iter().filter_map(|stunt| stunt.resref("StuntModel")));
            let camera = fields.resref("CameraModel").filter(|camera| !self.cameras.contains_key(camera));
            let files = |camera: ResRef| [ResType::MDL, ResType::MDX].map(|kind| ResId::new(camera, kind));
            let camera = camera.map(|camera| (camera, files(camera)));
            let Some((camera, [mdl, mdx])) = camera.filter(|(_, [mdl, _])| resources.find(*mdl).is_some()) else {
                continue;
            };
            match Model::read(&resources.read(mdl)?, &resources.read(mdx)?) {
                Ok(model) => drop(self.cameras.insert(camera, Arc::new(model))),
                Err(error) => ke_log::error!("{mdl}: {error}"),
            }
        }
        Ok(stunts)
    }

    /// Reads the path points and the layout of the module's area, and the walkmeshes of its rooms. The game has thousands of
    /// these files, and only the layout says which belong to the area.
    fn read_ground(&mut self, resources: &Resources) -> Result<(), ReadError> {
        let Some(area) = module::area_name(self) else { return Ok(()) };
        let paths = ResId::new(area, ResType::PTH);
        if resources.find(paths).is_some() {
            self.add(paths, resources.read(paths)?);
        }
        let layout = ResId::new(area, ResType::LYT);
        if resources.find(layout).is_none() {
            return Ok(());
        }
        self.add(layout, resources.read(layout)?);
        for room in self.rooms() {
            if resources.find(room).is_some() {
                self.add(room, resources.read(room)?);
            }
        }
        Ok(())
    }

    /// The walkmeshes that the layout of the module's area names.
    fn rooms(&self) -> Vec<ResId> {
        let layout = module::area_name(self).and_then(|area| self.get::<Lyt>(ResId::new(area, ResType::LYT)));
        let rooms = layout.map(|layout| layout.rooms.as_slice()).unwrap_or_default();
        rooms.iter().map(|room| ResId::new(room.model, ResType::WOK)).collect()
    }

    /// The same content, with the lengths of the recorded lines. Without them all lines go by as if nobody spoke them.
    #[must_use]
    pub fn with_lengths(mut self, lengths: Arc<Lengths>) -> Self {
        self.lengths = lengths;
        self
    }

    /// The game it belongs to.
    pub fn game(&self) -> Game {
        self.game
    }

    /// Takes in a file. One of the same name and type is replaced.
    pub fn add(&mut self, id: ResId, file: impl Into<Arc<[u8]>>) {
        self.entries.insert(id, Entry { bytes: file.into(), decoded: OnceLock::new() });
    }

    /// Takes in content that is already decoded, as tests make it.
    pub fn insert<T: Resource>(&mut self, id: ResId, value: T) {
        let decoded = OnceLock::from(Some(Box::new(value) as Box<dyn Any + Send + Sync>));
        self.entries.insert(id, Entry { bytes: Arc::default(), decoded });
    }

    /// The content with this name and type, unless there is no such file or it is damaged.
    pub fn get<T: Resource>(&self, id: ResId) -> Option<&T> {
        let entry = self.entries.get(&id)?;
        let decoded = entry.decoded.get_or_init(|| match T::read(id, &entry.bytes, self.code_page()) {
            Ok(value) => Some(Box::new(value)),
            Err(error) => {
                ke_log::error!("{id}: {error}");
                None
            }
        });
        decoded.as_ref()?.downcast_ref()
    }

    /// What an object of an area or an inventory is made from: its template, or what stands there itself.
    pub fn source<'a, T: Template>(&'a self, source: &'a Source<T>) -> Option<&'a T> {
        match source {
            Source::Template(name) => self.get(ResId::new(*name, T::KIND)),
            Source::Here(own) => Some(own),
        }
    }

    /// A script.
    pub fn script(&self, name: ResRef) -> Option<&Arc<Program>> {
        self.get(ResId::new(name, ResType::NCS))
    }

    /// A table, by its name without the extension.
    pub fn table(&self, name: &str) -> Option<&TwoDa> {
        self.get(ResId::new(ResRef::new(name)?, ResType::TWO_DA))
    }

    /// The rules that the tables make. `None` when one of them is missing or damaged.
    pub fn rules(&self) -> Option<&Rules> {
        let load = || Rules::load(self.game, |name| self.table(name).cloned());
        self.rules.get_or_init(|| load().inspect_err(|error| ke_log::error!("the rules: {error}")).ok()).as_ref()
    }

    /// How large the creatures of the game are and how fast they move. When a table is missing, all are alike and can't walk.
    pub fn bodies(&self) -> &Bodies {
        let load = || Bodies::load(|name| self.table(name).cloned());
        self.bodies
            .get_or_init(|| load().inspect_err(|error| ke_log::error!("the bodies: {error}")).unwrap_or_default())
    }

    /// The floors and walls of the module's area. `None` when nothing is known about its rooms.
    pub fn ground(&self) -> Option<&Ground> {
        let load = || {
            let table = self.table("surfacemat")?;
            let marked = |column: &str| {
                let column = table.column(column);
                let rows = (0..table.rows().min(64)).filter(|row| table.int(*row, column) == Some(1));
                rows.fold(0, |rows, row| rows | 1_u64 << row)
            };
            let surfaces = Surfaces { opaque: marked("lineofsight"), solid: marked("walkcheck") };
            let ground = Ground::new(self.rooms().into_iter().map(|room| self.get(room).cloned()), surfaces);
            (!ground.is_empty()).then_some(ground)
        };
        self.ground.get_or_init(load).as_ref()
    }

    /// The path points of the module's area.
    pub fn paths(&self) -> Option<&Pth> {
        self.get(ResId::new(module::area_name(self)?, ResType::PTH))
    }

    /// The walkmeshes of all kinds of doors and placeables.
    pub(crate) fn meshes(&self) -> &Meshes {
        self.meshes.get_or_init(|| Meshes::new(self))
    }

    /// What the tables say about how things look.
    pub(crate) fn looks(&self) -> &Looks {
        self.looks.get_or_init(|| Looks::read(|name| self.table(name)))
    }

    /// How the clips of bodies are played.
    pub(crate) fn animations(&self) -> &Rows {
        self.animations.get_or_init(|| Rows::read(self.table("animations"), self.table("dialoganimations")))
    }

    /// The clips of the models.
    pub(crate) fn models(&self) -> &Models {
        &self.models
    }

    /// A model that moves the camera of a cutscene.
    pub(crate) fn camera_model(&self, name: ResRef) -> Option<&Arc<Model>> {
        self.cameras.get(&name)
    }

    /// Where a camera looks that shows a model: at its node `camerahook`, in the space of the model.
    pub(crate) fn camera_hook(&self, model: ResRef) -> Option<Vec3> {
        self.camera_hooks.get(&model).copied()
    }

    /// Takes in a model that moves the camera of a cutscene.
    pub fn insert_camera(&mut self, name: ResRef, model: Model) {
        self.cameras.insert(name, Arc::new(model));
    }

    /// Takes in where a camera looks that shows a model.
    pub fn insert_camera_hook(&mut self, model: ResRef, place: Vec3) {
        self.camera_hooks.insert(model, place);
    }

    /// Decodes all conversations. In K2 that takes a third of a second, and the largest alone longer than a step, so somebody
    /// should do it in the background as soon as the game runs. Nothing else depends on it.
    pub fn decode_conversations(&self) {
        for id in self.entries.keys().filter(|id| id.kind == ResType::DLG) {
            self.get::<Dlg>(*id);
        }
    }

    /// Whether the game has a texture with this name.
    pub(crate) fn has_texture(&self, name: ResRef) -> bool {
        self.textures.contains(&name)
    }

    /// Whether the party can go to a module.
    pub(crate) fn has_module(&self, name: ResRef) -> bool {
        self.modules.is_empty() || self.modules.contains(&name)
    }

    /// Takes in the name of a module. As soon as there is one, there are no others than these.
    pub fn insert_module(&mut self, name: ResRef) {
        self.modules.insert(name);
    }

    /// Takes in the name of a texture.
    pub fn insert_texture(&mut self, name: ResRef) {
        self.textures.insert(name);
    }

    /// Takes in what a model says about its clips.
    pub fn insert_clips(&mut self, model: ResRef, clips: ClipList) {
        self.models.insert(model, clips);
    }

    /// Takes in a model of a race or a turret, with all that is in it.
    pub fn insert_model(&mut self, name: ResRef, model: Arc<Model>) {
        self.ride.insert(name, model);
    }

    /// The race or the turret of the module's area, when it has one.
    pub(crate) fn course(&self) -> Option<&ride::Course> {
        self.ride.course(self)
    }

    /// The same meshes, in the form in which bodies run into them.
    pub(crate) fn shapes(&self) -> &Shapes {
        self.shapes.get_or_init(|| Shapes::new(self.meshes()))
    }

    /// Takes in the texts of the game.
    pub fn insert_texts(&mut self, texts: TalkTable) {
        self.texts = Some(Arc::new(texts));
    }

    /// The page of the letters in the files. Without texts it is that of English.
    pub(crate) fn code_page(&self) -> CodePage {
        self.texts.as_ref().map_or(CodePage::Western, |texts| texts.code_page())
    }

    /// A text from a file, such as a tag, as scripts have it: in the code page of the game.
    pub fn encode(&self, text: &str) -> Text {
        // The letters come from the same code page, so none can be missing.
        self.code_page().encode(text).map(|text| Text::new(&text)).unwrap_or_default()
    }

    /// The other way round, for screens.
    pub fn decode(&self, text: &Text) -> String {
        self.code_page().decode(text.as_bytes())
    }

    /// How long the recording of a line is, in milliseconds. `None` when there is none.
    pub fn voice_length(&self, name: ResRef) -> Option<u32> {
        self.lengths.voices.get(&name).copied()
    }

    /// How long a movie is, in milliseconds. `None` when there is none.
    pub fn movie_length(&self, name: ResRef) -> Option<u32> {
        self.lengths.movies.get(&name).copied()
    }

    /// Takes in the length of a movie, as tests make it.
    pub fn insert_movie(&mut self, name: ResRef, millis: u32) {
        Arc::make_mut(&mut self.lengths).movies.insert(name, millis);
    }

    /// Takes in the length of a recording, as tests make it.
    pub fn insert_voice(&mut self, name: ResRef, millis: u32) {
        Arc::make_mut(&mut self.lengths).voices.insert(name, millis);
    }

    /// The recording that belongs to a text of the game.
    pub fn sound_of(&self, number: u32) -> Option<ResRef> {
        self.texts.as_ref()?.line(number, Gender::Male)?.sound
    }

    /// A text of the game by its number, in the words for a man or a woman. Empty when there is none.
    pub fn text(&self, number: u32, gender: Gender) -> Text {
        self.texts.as_ref().map(|texts| self.encode(&texts.text(number, gender))).unwrap_or_default()
    }

    /// Something that the player wrote, in the form of a text that has its own words.
    pub(crate) fn written(&self, words: &str) -> LocString {
        let language = self.texts.as_ref().map(|texts| texts.language()).unwrap_or_default();
        let words = self.encode(words).as_bytes().to_vec();
        LocString { strref: None, texts: vec![(2 * language.0, words.clone()), (2 * language.0 + 1, words)] }
    }

    /// The words of a text that has its own or a number.
    pub fn words(&self, text: &LocString, gender: Gender) -> Text {
        let language = self.texts.as_ref().map(|texts| texts.language()).unwrap_or_default();
        match (text.text(language, gender), text.strref) {
            (Some(own), _) => Text::new(own),
            (None, Some(number)) => self.text(number, gender),
            (None, None) => Text::default(),
        }
    }

    /// The same words in the form in which a screen gets them.
    pub fn phrase(&self, text: &LocString, gender: Gender) -> Words {
        let language = self.texts.as_ref().map(|texts| texts.language()).unwrap_or_default();
        match (text.text(language, gender), text.strref) {
            (None, Some(number)) => Words::Number(number),
            (own, _) => Words::Own(self.code_page().decode(own.unwrap_or_default())),
        }
    }

    /// The names and types of all files.
    pub fn ids(&self) -> impl Iterator<Item = ResId> {
        self.entries.keys().copied()
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Content({:?}, {} files)", self.game, self.entries.len())
    }
}
