use std::fmt::Display;
use std::path::PathBuf;

use ke_formats::{Install, ResRef, ResType};
use ke_jobs::Background;
use ke_reflect::{CommandError, Deadline, Reflect, commands, page};

use crate::asset::Converter;
use crate::layers::PICTURES;
use crate::{
    AnyHandle, AssetKind, Assets, Layer, Layers, Listing, Options, Priority, Problem, Progress, Usage, module_assets,
};

/// Lets tools look at the content of an installed game, by [commands](ke_reflect::Commands).
#[derive(Debug, Default)]
pub struct AssetDesk {
    store: Option<PathBuf>,
    open: Option<Open>,
}

#[derive(Debug)]
struct Open {
    assets: Assets,
    module: Option<ResRef>,
}

const CLOSED: &str = "no content is open; `open_assets` opens that of an installed game";

/// How many bytes stay loaded that nobody looks at right now.
const BUDGET: u64 = 1 << 30;

/// How many bytes the folder with converted assets may take.
const STORE_BUDGET: u64 = 6 << 30;

/// The content that was opened.
#[derive(Reflect)]
struct Opened {
    /// How many textures there are.
    textures: u32,
    /// How many models there are.
    models: u32,
}

/// Assets of a module.
#[derive(Reflect)]
struct AssetList {
    assets: Vec<Listing>,
    /// How many there are altogether.
    count: u32,
    /// How many of them weren't loaded in time. They can need others that aren't listed yet.
    waiting: u32,
    /// How many bytes all of them take.
    #[reflect(unit = "bytes")]
    bytes: u64,
    /// The `cursor` for the rest of the list, if there is more.
    next: Option<String>,
}

/// Where an asset comes from.
#[derive(Reflect)]
struct Sources {
    /// Every file with its name, wherever it lies. Of each type the one that counts comes first.
    files: Vec<SourceFile>,
}

#[derive(Reflect)]
struct SourceFile {
    file: String,
    layer: Layer,
    /// Where it lies in the folder of its layer, or the archive that holds it.
    place: String,
    #[reflect(unit = "bytes")]
    size: u64,
    /// Whether the asset is made of it. The others are covered.
    used: bool,
}

/// What is missing or broken.
#[derive(Reflect)]
struct Missing {
    problems: Vec<Problem>,
    /// How many assets weren't loaded in time.
    waiting: u32,
    /// The `cursor` for the rest of the list, if there is more.
    next: Option<String>,
}

#[commands]
impl AssetDesk {
    /// Opens the content of an installed game for the other commands about assets.
    fn open_assets(
        &mut self,
        /// The folder of the installed game. It is only read.
        folder: String,
        /// A module whose files count too, such as `end_m01aa`. `list_assets` lists what it is made of.
        #[reflect(default)]
        module: Option<ResRef>,
    ) -> Result<Opened, CommandError> {
        let mut resources = Install::open(folder).map_err(refused)?.resources().clone();
        if let Some(module) = module {
            resources.mount_module(module, None).map_err(refused)?;
        }
        let layers = Layers::new(resources);
        let opened =
            Opened { textures: layers.textures().len() as u32, models: layers.names(ResType::MDL).len() as u32 };
        let background = Background::for_this_machine().map_err(refused)?;
        // Only one can write to the store at a time.
        self.open = None;
        let assets = Assets::new(
            layers,
            &background,
            &Options { store: self.store.clone(), store_budget: STORE_BUDGET, budget: BUDGET },
        );
        self.open = Some(Open { assets, module });
        Ok(opened)
    }

    /// Lists the textures and models that the files of the open module name, and all that these need. Loads them for that.
    fn list_assets(
        &self,
        /// Only assets of this kind.
        #[reflect(default)]
        kind: Option<AssetKind>,
        /// How many to list at most.
        #[reflect(default = 20, range = 1..=500)]
        limit: u32,
        /// `next` of the answer before, to go on with the list.
        #[reflect(default)]
        cursor: Option<String>,
        deadline: Deadline,
    ) -> Result<AssetList, CommandError> {
        let open = self.open.as_ref().ok_or(CLOSED)?;
        if open.module.is_none() {
            return Err("no module is open; give `open_assets` one".into());
        }
        let mut list = open.assets.list(&open.load_module(deadline)?);
        list.retain(|asset| kind.is_none_or(|kind| asset.kind == kind));
        let count = list.len() as u32;
        let waiting = list.iter().filter(|asset| asset.progress == Progress::Waiting).count() as u32;
        let bytes = list.iter().map(|asset| asset.bytes).sum();
        let (assets, next) = page(list, limit, cursor.as_deref())?;
        Ok(AssetList { assets, count, waiting, bytes, next })
    }

    /// Says which files have the name of an asset, where they lie, and which of them it is made of.
    fn asset_sources(
        &self,
        /// The kind of the asset. A model, its rig and its shape are made of the same files.
        kind: AssetKind,
        /// Its name, without an ending.
        name: String,
    ) -> Result<Sources, CommandError> {
        let layers = self.open.as_ref().ok_or(CLOSED)?.assets.layers();
        let name = name.to_ascii_lowercase();
        let used = (Converter::for_kind(kind).files)(&layers, &name).unwrap_or_default();
        let types = match kind {
            AssetKind::Texture => PICTURES.into_iter().chain([ResType::TXI]).collect(),
            _ => vec![ResType::MDL, ResType::MDX],
        };
        let files: Vec<SourceFile> = types
            .into_iter()
            .flat_map(|kind| layers.find_all(&name, kind))
            .map(|file| SourceFile {
                file: format!("{name}.{}", file.kind()),
                layer: file.layer(),
                place: file.place().into_owned(),
                size: file.size(),
                used: used.iter().any(|used| (used.kind(), used.place()) == (file.kind(), file.place())),
            })
            .collect();
        if files.is_empty() { Err(format!("there is no {kind} called {name}").into()) } else { Ok(Sources { files }) }
    }

    /// Converts assets that aren't stored yet, so that they load quickly from then on. What isn't done in time goes on in
    /// the background, and the same command says how far it is.
    fn convert_assets(
        &mut self,
        /// Everything the game has, instead of what the open module needs.
        #[reflect(default)]
        all: bool,
        deadline: Deadline,
    ) -> Result<Usage, CommandError> {
        let open = self.open.as_ref().ok_or(CLOSED)?;
        open.load_module(deadline)?;
        if all {
            if open.assets.usage().to_convert == 0 {
                open.assets.convert_all();
            }
            open.assets.wait_for_conversion(deadline.left());
        }
        Ok(open.assets.usage())
    }

    /// Lists textures and models that are missing or broken, and who needs them: those of the open module, and all that
    /// were converted.
    fn missing_assets(
        &self,
        /// How many to list at most.
        #[reflect(default = 20, range = 1..=500)]
        limit: u32,
        /// `next` of the answer before, to go on with the list.
        #[reflect(default)]
        cursor: Option<String>,
        deadline: Deadline,
    ) -> Result<Missing, CommandError> {
        let open = self.open.as_ref().ok_or(CLOSED)?;
        open.load_module(deadline)?;
        let (problems, next) = page(open.assets.problems(), limit, cursor.as_deref())?;
        Ok(Missing { problems, waiting: open.assets.usage().waiting, next })
    }
}

impl AssetDesk {
    /// Starts with nothing open. `store` is the folder for converted assets, as in [`Options`].
    pub fn new(store: Option<PathBuf>) -> Self {
        Self { store, open: None }
    }

    /// Lets tools look at what the program itself has loaded, until they open something else. `module` is the one that is
    /// mounted.
    pub fn show(&mut self, assets: Assets, module: Option<ResRef>) {
        self.open = Some(Open { assets, module });
    }
}

impl Open {
    /// Loads what the files of the module name and what that needs, as far as there is time.
    fn load_module(&self, deadline: Deadline) -> Result<Vec<AnyHandle>, CommandError> {
        if self.module.is_none() {
            return Ok(Vec::new());
        }
        let names = module_assets(self.assets.layers().game()).map_err(refused)?;
        let handles = self.assets.ask_all(&names, Priority::Soon);
        self.assets.wait(deadline.left());
        Ok(handles)
    }
}

fn refused(error: impl Display) -> CommandError {
    CommandError::Refused(error.to_string())
}
