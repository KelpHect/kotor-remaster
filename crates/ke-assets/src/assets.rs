use std::collections::BTreeSet;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock, RwLockReadGuard, Weak};
use std::time::{Duration, Instant};

use ke_formats::{ReadError, ResType, model};
use ke_jobs::{Background, Requests, promptly};
use ke_platform::FolderWatch;
use ke_reflect::Reflect;

use crate::asset::AssetKind;
use crate::layers::{Layer, Layers};
use crate::load::{Fault, load, prepare};
use crate::shelf::{Job, Outcome, Shelf};
use crate::store::Store;
use crate::{AnyHandle, Asset, Handle, Rig};

const UNPOISONED: &str = "nothing panics while the assets are locked";

/// All content the program uses, found and loaded by name.
///
/// An asset is asked for by a [`Handle`] and loaded on background threads, together with what it can't be shown without. No
/// function that a frame needs waits for that: [`get`](Self::get) says how far it is. A [`Hold`] keeps an asset; what nobody
/// holds stays as long as the memory budget allows. When a file on the disk changes, or another module is mounted, assets
/// that come from other files now are loaded again and change in their place.
///
/// What an asset was converted to is stored on the disk, so that the next start only reads it.
///
/// Clones share everything. Any thread may use them.
#[derive(Clone)]
pub struct Assets(Arc<Owner>);

/// Ends the work on the threads when the last [`Assets`] goes.
struct Owner(Arc<Shared>);

/// How [`Assets`] use the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The folder for converted assets, which grows to a few GB with a whole game. Without one everything is converted anew
    /// in every run.
    pub store: Option<PathBuf>,
    /// How many bytes the folder may take. What is converted ahead of its use leaves an eighth of them to the rest, and 2 GB
    /// of the disk to other programs.
    pub store_budget: u64,
    /// How many bytes may be loaded before assets that nobody holds are dropped.
    pub budget: u64,
}

/// How soon an asset is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// Some time, such as the area behind the next door.
    Ahead,
    /// Before the player can go on.
    Soon,
    /// It should be in the picture already.
    Now,
}

/// How far an asset is.
#[derive(Clone, Debug, PartialEq)]
pub enum State<T> {
    /// It isn't there. Holding it loads it.
    Waiting,
    /// It is there.
    Ready(Arc<T>),
    /// There is no such asset, or it is broken. This is shown instead, a pattern or a form that can't be overlooked.
    ///
    /// The games name a few textures that they don't have. The original gives such a mesh the empty texture 0 (K1 0x00420970),
    /// with which OpenGL draws as if the texture unit was off. Classic has to look like that and not show the pattern.
    StandIn(Arc<T>),
}

/// Keeps an asset, and what it needs, loaded.
#[derive(Debug)]
pub struct Hold<T: Asset> {
    handle: Handle<T>,
    assets: Assets,
}

/// Something that is missing or broken.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub struct Problem {
    /// The kind of asset.
    pub kind: AssetKind,
    /// Its name.
    pub name: Box<str>,
    /// What is wrong.
    pub text: String,
    /// Assets that need it.
    pub needed_by: Vec<Box<str>>,
}

/// What is known of an asset.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub struct Listing {
    /// Its kind.
    pub kind: AssetKind,
    /// Its name.
    pub name: Box<str>,
    /// How far it is.
    pub progress: Progress,
    /// How many bytes it takes.
    #[reflect(unit = "bytes")]
    pub bytes: u64,
    /// Where it came from, unless it is a stand-in.
    pub origin: Option<Origin>,
}

/// A [`State`] without the asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub enum Progress {
    /// It isn't there.
    Waiting,
    /// It is there.
    Ready,
    /// It is missing or broken, and something else is shown.
    StandIn,
}

/// Where a loaded asset came from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub struct Origin {
    /// The layer of its main file.
    pub layer: Layer,
    /// Its files, or the archives they lie in, as paths in the game's folder or in ours.
    pub places: Vec<String>,
}

/// How much is loaded, and how it got there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Usage {
    /// How many assets are loaded.
    pub loaded: u32,
    /// How many bytes they take, on the graphics card or in main memory.
    #[reflect(unit = "bytes")]
    pub bytes: u64,
    /// How many of these bytes somebody holds.
    #[reflect(unit = "bytes")]
    pub held_bytes: u64,
    /// How many are still to be loaded.
    pub waiting: u32,
    /// How many were converted since the start.
    pub converted: u32,
    /// How many came from the store.
    pub from_store: u32,
    /// How many are left of those that are converted ahead of their use.
    pub to_convert: u32,
}

struct Shared {
    shelf: Mutex<Shelf>,
    /// Signalled whenever a job ends.
    job_ended: Condvar,
    /// Every job reads it as long as it runs. The first one opens it.
    store: RwLock<Storage>,
    requests: Mutex<Requests<()>>,
}

enum Storage {
    /// Its folder, and how many bytes that may take.
    Unopened(PathBuf, u64),
    Open(Box<Store>),
    None,
}

impl Assets {
    /// Starts with nothing loaded. When the store can't be opened, the log says so and everything works without it.
    pub fn new(layers: Layers, background: &Background, options: &Options) -> Self {
        let shared = Shared {
            shelf: Mutex::new(Shelf::new(layers, background.threads(), options.budget)),
            job_ended: Condvar::new(),
            store: RwLock::new(match &options.store {
                Some(folder) => Storage::Unopened(folder.clone(), options.store_budget),
                None => Storage::None,
            }),
            requests: Mutex::new(background.requests()),
        };
        let this = Self(Arc::new(Owner(Arc::new(shared))));
        // Nobody has to wait for that, and the first asset comes sooner.
        this.lock().open_store();
        Shared::call_threads(this.shared());
        this
    }

    /// The handle of the asset with this name, without regard to case. It is the same whenever it is asked for, whether there
    /// is such an asset or not.
    pub fn handle<T: Asset>(&self, name: &str) -> Handle<T> {
        Handle::new(self.lock().slot(T::KIND, name))
    }

    /// The name of an asset.
    pub fn name<T: Asset>(&self, handle: Handle<T>) -> Arc<str> {
        self.lock().name(handle.slot)
    }

    /// Loads an asset and what it needs, and keeps it until the hold is dropped.
    pub fn hold<T: Asset>(&self, handle: Handle<T>, priority: Priority) -> Hold<T> {
        self.change(|shelf| shelf.hold(handle.slot, priority));
        Hold { handle, assets: self.clone() }
    }

    /// Loads an asset and what it needs, without keeping it beyond the memory budget.
    pub fn ask<T: Asset>(&self, handle: Handle<T>, priority: Priority) {
        self.change(|shelf| shelf.ask(handle.slot, priority));
    }

    /// Loads assets by their names, as [`ask`](Self::ask) does with one. [`module_assets`](crate::module_assets) names those
    /// of a module.
    pub fn ask_all<'a>(
        &self,
        assets: impl IntoIterator<Item = &'a (AssetKind, Box<str>)>,
        priority: Priority,
    ) -> Vec<AnyHandle> {
        let mut handles = Vec::new();
        self.change(|shelf| {
            for (kind, name) in assets {
                let slot = shelf.slot(*kind, name);
                shelf.ask(slot, priority);
                handles.push(AnyHandle::new(*kind, slot));
            }
        });
        handles
    }

    /// What is known of these assets and of all that they need, in the order of kinds and names.
    pub fn list(&self, assets: &[AnyHandle]) -> Vec<Listing> {
        self.lock().list(assets.iter().map(|asset| asset.slot()))
    }

    /// What there is of an asset right now. Never waits for loading.
    pub fn get<T: Asset>(&self, handle: Handle<T>) -> State<T> {
        let Some((value, is_stand_in)) = self.lock().shown(handle.slot) else { return State::Waiting };
        let value = value.downcast().expect("a slot holds what its kind says");
        if is_stand_in { State::StandIn(value) } else { State::Ready(value) }
    }

    /// Hands out the data of a loaded asset: pixels, or vertices and meshlets. Whoever brings it to the graphics card takes
    /// it once; it isn't kept a second time in main memory. `None` when it isn't loaded or was taken.
    pub fn take_data<T: Asset>(&self, handle: Handle<T>) -> Option<Vec<u8>> {
        self.lock().take_data(handle.slot)
    }

    /// Loads the data of an asset again that was taken, because the graphics card has lost it. The asset is among the
    /// [`changes`](Self::changes) when it is there.
    pub fn restore_data<T: Asset>(&self, handle: Handle<T>) {
        self.change(|shelf| shelf.restore_data(handle.slot));
    }

    /// Whether an asset and everything it needs is loaded, or known to be missing.
    pub fn is_complete<T: Asset>(&self, handle: Handle<T>) -> bool {
        self.lock().is_complete(handle.slot)
    }

    /// The models that `ke_anim::Skeleton` is made from: that of the rig, then the one it builds on, and so on. `None` until
    /// all are loaded.
    pub fn rigs(&self, handle: Handle<Rig>) -> Option<Vec<Arc<model::Model>>> {
        let mut rigs: Vec<Arc<model::Model>> = Vec::new();
        let (mut next, mut seen) = (Some(handle), BTreeSet::new());
        while let Some(handle) = next {
            // A broken mod can lead back to where it started.
            if !seen.insert(handle) {
                break;
            }
            let model = self.get(handle).shown()?.model().clone();
            next = model.supermodel.map(|name| self.handle(name.as_str()));
            rigs.push(model);
        }
        Some(rigs)
    }

    /// The assets that were loaded, swapped or dropped since the last call with the same `seen`, which starts at 0.
    pub fn changes(&self, seen: &mut u64) -> Vec<AnyHandle> {
        self.lock().changes(seen)
    }

    /// Searches these layers from now on.
    ///
    /// Held assets that come from other files there are loaded again and stay as they are until then.
    pub fn mount(&self, layers: Layers) {
        self.change(|shelf| shelf.mount(layers));
    }

    /// Changes something about the layers that are searched, as [`mount`](Self::mount) does with all of them. Changes from
    /// several threads don't get lost. `change` must not read files, because everybody else waits for it.
    pub fn change_layers(&self, change: impl FnOnce(&mut Layers)) {
        self.change(|shelf| {
            let mut layers = (*shelf.layers()).clone();
            change(&mut layers);
            shelf.mount(layers);
        });
    }

    /// Looks for loose files that came, went or changed, and loads what depends on them again.
    ///
    /// It lists folders, so it doesn't belong on the thread of the game or the renderer.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn refresh(&self) -> Result<(), ReadError> {
        self.mount(self.layers().reread()?);
        Ok(())
    }

    /// Calls [`refresh`](Self::refresh) whenever something changes in a folder with loose files, until the result is dropped.
    ///
    /// The folders are those that are there now.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no more threads or events.
    pub fn watch(&self) -> io::Result<FolderWatch> {
        // A program that saves a file writes it in several pieces.
        const QUIET: Duration = Duration::from_millis(150);
        let owner = Arc::downgrade(&self.0);
        FolderWatch::new(&self.layers().loose_folders(), QUIET, move || {
            if let Some(owner) = owner.upgrade()
                && let Err(error) = Self(owner).refresh()
            {
                ke_log::warn!("changed files are not loaded again: {error}");
            }
        })
    }

    /// The layers that are searched.
    pub fn layers(&self) -> Arc<Layers> {
        self.lock().layers()
    }

    /// Converts all textures and models that can be found now, while nothing else is to be loaded, so that later loading only
    /// reads them. Without a store that is of no use.
    pub fn convert_all(&self) {
        let layers = self.layers();
        let (textures, models) = (layers.textures(), layers.names(ResType::MDL));
        let kinds = [AssetKind::Model, AssetKind::Rig, AssetKind::Shape];
        let models = models.iter().flat_map(|name| kinds.map(|kind| (kind, Arc::from(&**name))));
        let all = models.chain(textures.iter().map(|name| (AssetKind::Texture, Arc::from(&**name)))).collect();
        self.change(|shelf| shelf.convert_ahead(all));
    }

    /// Converts the assets of these modules, and what they need, before all others that
    /// [`convert_all`](Self::convert_all) has listed. It takes the place of what was asked for in this way before.
    ///
    /// The names are those of [`module_assets`](crate::module_assets), and the layers those in which they will be found when
    /// somebody goes there.
    pub fn convert_next(&self, modules: impl IntoIterator<Item = (Layers, BTreeSet<(AssetKind, Box<str>)>)>) {
        const OF_MODELS: [AssetKind; 3] = [AssetKind::Model, AssetKind::Rig, AssetKind::Shape];
        let mut all = Vec::new();
        for (layers, assets) in modules {
            let layers = Arc::new(layers);
            for (kind, name) in &assets {
                let kinds = if *kind == AssetKind::Model { &OF_MODELS[..] } else { std::slice::from_ref(kind) };
                all.extend(kinds.iter().map(|kind| (*kind, Arc::from(&**name), layers.clone())));
            }
        }
        self.change(|shelf| shelf.convert_next(all));
    }

    /// How many threads may convert assets ahead of their use at once: at least one, and one less than there are.
    pub fn set_converters(&self, count: usize) {
        self.change(|shelf| shelf.set_converters(count));
    }

    /// Everything that turned out to be missing or broken, in the order of the names.
    pub fn problems(&self) -> Vec<Problem> {
        self.lock().problems()
    }

    /// Where an asset came from. `None` when it isn't loaded or a stand-in.
    pub fn origin<T: Asset>(&self, handle: Handle<T>) -> Option<Origin> {
        self.lock().origin(handle.slot)
    }

    /// How much is loaded.
    pub fn usage(&self) -> Usage {
        self.lock().usage()
    }

    /// Changes how many bytes may be loaded before assets that nobody holds are dropped.
    pub fn set_budget(&self, bytes: u64) {
        self.lock().set_budget(bytes);
    }

    /// Waits until everything that was asked for is loaded, for tools, tests and threads that have nothing else to do. Says
    /// whether it was in time.
    pub fn wait(&self, longest: Duration) -> bool {
        self.wait_until(longest, |usage| usage.waiting == 0)
    }

    /// Waits until everything that [`convert_all`](Self::convert_all) listed is converted. Says whether it was in time.
    pub fn wait_for_conversion(&self, longest: Duration) -> bool {
        self.wait_until(longest, |usage| usage.waiting + usage.to_convert == 0)
    }

    fn wait_until(&self, longest: Duration, is_done: impl Fn(&Usage) -> bool) -> bool {
        let end = Instant::now() + longest;
        let mut shelf = self.lock();
        while !is_done(&shelf.usage()) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            shelf = self.shared().job_ended.wait_timeout(shelf, left).expect(UNPOISONED).0;
        }
        true
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.0.0
    }

    fn lock(&self) -> MutexGuard<'_, Shelf> {
        self.shared().lock()
    }

    /// Does something that can give the threads more to do.
    fn change(&self, action: impl FnOnce(&mut Shelf)) {
        action(&mut self.lock());
        Shared::call_threads(self.shared());
    }
}

impl Drop for Owner {
    /// Closes the store, so that it can be opened again right after. That waits for the jobs that have begun.
    fn drop(&mut self) {
        self.0.lock().close();
        *self.0.store.write().expect(UNPOISONED) = Storage::None;
    }
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Assets").field(&self.usage()).finish()
    }
}

impl<T: Asset> Hold<T> {
    /// The handle.
    pub fn handle(&self) -> Handle<T> {
        self.handle
    }

    /// What there is of the asset right now.
    pub fn get(&self) -> State<T> {
        self.assets.get(self.handle)
    }
}

impl<T: Asset> Clone for Hold<T> {
    fn clone(&self) -> Self {
        self.assets.hold(self.handle, Priority::Ahead)
    }
}

impl<T: Asset> Drop for Hold<T> {
    fn drop(&mut self) {
        self.assets.lock().release(self.handle.slot);
    }
}

impl<T> State<T> {
    /// The asset or its stand-in.
    pub fn shown(self) -> Option<Arc<T>> {
        match self {
            Self::Waiting => None,
            Self::Ready(value) | Self::StandIn(value) => Some(value),
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().expect(UNPOISONED)
    }

    /// Gives threads something to do, as long as there is more to do than there are threads at it.
    fn call_threads(this: &Arc<Self>) {
        let wanted = this.lock().take_helpers();
        let mut requests = this.requests.lock().expect(UNPOISONED);
        // The results are nothing; taking them only empties the list.
        while requests.take_ready().is_some() {}
        for _ in 0..wanted {
            let shared = Arc::downgrade(this);
            requests.ask(move || Self::work(&shared));
        }
    }

    /// Does the most urgent job. Runs on a background thread, and lets others have it between two jobs.
    fn work(shared: &Weak<Self>) {
        // Gone with the last `Assets`: nobody wants the rest.
        let Some(this) = shared.upgrade() else { return };
        let storage = this.open_storage();
        let Some(job) = promptly(|| this.lock().next_job()) else { return };
        let store = if let Storage::Open(store) = &*storage { Some(&**store) } else { None };
        // A panic is a fault of the converter. It costs this asset, not the game.
        let outcome = catch_unwind(AssertUnwindSafe(|| Self::run(&job, store)));
        drop(storage);
        let fault = || Outcome::Faulty(Fault::Broken("the converter failed; the log says where".into()));
        let outcome = outcome.unwrap_or_else(|_| fault());
        promptly(|| {
            this.lock().finish(job, outcome);
            Self::call_threads(&this);
        });
        this.job_ended.notify_all();
    }

    fn open_storage(&self) -> RwLockReadGuard<'_, Storage> {
        let storage = self.store.read().expect(UNPOISONED);
        if !matches!(*storage, Storage::Unopened(..)) {
            return storage;
        }
        drop(storage);
        let mut storage = self.store.write().expect(UNPOISONED);
        // Another thread may have been quicker.
        if let Storage::Unopened(folder, budget) = &*storage {
            *storage = match Store::open(folder, *budget) {
                Ok(store) => Storage::Open(Box::new(store)),
                Err(error) => {
                    ke_log::error!("converted assets aren't stored in {}: {error}", folder.display());
                    Storage::None
                }
            };
        }
        drop(storage);
        self.store.read().expect(UNPOISONED)
    }

    fn run(job: &Job, store: Option<&Store>) -> Outcome {
        if let Some(store) = store {
            store.look_again_in(job.epoch());
        }
        match job {
            Job::OpenStore => Outcome::Unchanged,
            Job::Load { kind, name, known, layers, .. } => match load(layers, *kind, name, *known, store) {
                Ok(None) => Outcome::Unchanged,
                Ok(Some(loaded)) => Outcome::Loaded(Box::new(loaded)),
                Err(fault) => Outcome::Faulty(fault),
            },
            Job::Prepare { kind, name, layers, is_next, .. } => {
                let Some(store) = store.filter(|store| store.has_room_ahead()) else { return Outcome::Full };
                match prepare(layers, *kind, name, store, *is_next) {
                    Ok((is_new, needs)) => Outcome::Prepared { is_new, needs },
                    Err(fault) => Outcome::Faulty(fault),
                }
            }
        }
    }
}
