use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use ke_formats::ReadError;
use ke_jobs::{Background, Requests};
use ke_reflect::Reflect;

use crate::asset::{AnyAsset, AssetKind, Converter, Made};
use crate::layers::{Layer, Layers};
use crate::{AnyHandle, Asset, Handle};

const UNPOISONED: &str = "nothing panics while the assets are locked";

/// All content the program uses, found and loaded by name.
///
/// An asset is asked for by a [`Handle`] and loaded on background threads, together with what it can't be shown without. No
/// function that a frame needs waits for that: [`get`](Self::get) says how far it is. A [`Hold`] keeps an asset; what nobody
/// holds stays as long as the memory budget allows. When a file on the disk changes, or another module is mounted, assets
/// that come from other files now are loaded again and change in their place.
///
/// Clones share everything. Any thread may use them.
#[derive(Clone)]
pub struct Assets(Arc<Shared>);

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

/// Where a loaded asset came from.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Origin {
    /// The layer of its main file.
    pub layer: Layer,
    /// Its files, or the archives they lie in, as paths in the game's folder or in ours.
    pub places: Vec<String>,
}

/// How much is loaded.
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
}

struct Shared {
    state: Mutex<Shelf>,
    /// Signalled whenever a load ends.
    load_ended: Condvar,
}

/// Everything behind the lock.
struct Shelf {
    layers: Arc<Layers>,
    /// Counts how often the layers changed.
    epoch: u32,
    names: [HashMap<Arc<str>, u32>; AssetKind::COUNT],
    slots: Vec<Slot>,
    /// Counts the changes that [`Assets::changes`] reports, and names the slot of each. A slot is in it once, with its latest.
    changes: BTreeMap<u64, u32>,
    revision: u64,
    /// By priority. A slot that got another priority or was loaded since is skipped.
    queues: [VecDeque<u32>; 3],
    unfinished: u32,
    problems: BTreeMap<(AssetKind, Arc<str>), String>,
    /// Loaded assets that nobody holds, the longest unused first.
    unheld: BTreeSet<(u64, u32)>,
    clock: u64,
    budget: u64,
    bytes: u64,
    held_bytes: u64,
    requests: Requests<()>,
    threads: usize,
    /// Jobs that were given to the threads and haven't ended.
    helpers: usize,
}

/// What is known of one asset.
struct Slot {
    kind: AssetKind,
    name: Arc<str>,
    /// The [`Hold`]s on it, and the held assets that need it.
    holders: u32,
    /// Somebody wants it without holding it.
    asked: bool,
    activity: Activity,
    content: Option<Content>,
    /// Whether [`Assets::get`] shows the content. Not when nobody held it while the layers changed, until it was compared with
    /// the files.
    shown: bool,
    /// The epoch in which the content was compared with the files.
    checked: u32,
    revision: u64,
    last_used: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Idle,
    Waiting(Priority),
    Loading,
}

struct Content {
    value: AnyAsset,
    /// Gone once it was taken.
    data: Option<Vec<u8>>,
    /// Of value and data together.
    bytes: u64,
    needs: Vec<u32>,
    /// `None` for a stand-in.
    origin: Option<Origin>,
}

/// What a thread has to load.
struct Job {
    slot: u32,
    kind: AssetKind,
    name: Arc<str>,
    layers: Arc<Layers>,
    epoch: u32,
}

/// An asset that was made, and where from.
struct Loaded {
    made: Made,
    origin: Origin,
}

impl Assets {
    /// Starts with nothing loaded.
    ///
    /// `budget` is how many bytes may be loaded before assets that nobody holds are dropped.
    pub fn new(layers: Layers, background: &Background, budget: u64) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(Shelf {
                layers: Arc::new(layers),
                epoch: 0,
                names: Default::default(),
                slots: Vec::new(),
                changes: BTreeMap::new(),
                revision: 0,
                queues: Default::default(),
                unfinished: 0,
                problems: BTreeMap::new(),
                unheld: BTreeSet::new(),
                clock: 0,
                budget,
                bytes: 0,
                held_bytes: 0,
                requests: background.requests(),
                threads: background.threads(),
                helpers: 0,
            }),
            load_ended: Condvar::new(),
        }))
    }

    /// The handle of the asset with this name, without regard to case. It is the same whenever it is asked for, whether there
    /// is such an asset or not.
    pub fn handle<T: Asset>(&self, name: &str) -> Handle<T> {
        Handle::new(self.lock().slot(T::KIND, name))
    }

    /// The name of an asset.
    pub fn name<T: Asset>(&self, handle: Handle<T>) -> Arc<str> {
        self.lock().slots[handle.slot as usize].name.clone()
    }

    /// Loads an asset and what it needs, and keeps it until the hold is dropped.
    pub fn hold<T: Asset>(&self, handle: Handle<T>, priority: Priority) -> Hold<T> {
        let mut shelf = self.lock();
        shelf.hold(handle.slot, priority);
        shelf.call_threads(&self.0);
        Hold { handle, assets: self.clone() }
    }

    /// Loads an asset and what it needs, without keeping it beyond the memory budget.
    pub fn ask<T: Asset>(&self, handle: Handle<T>, priority: Priority) {
        let mut shelf = self.lock();
        shelf.slots[handle.slot as usize].asked = true;
        shelf.want(handle.slot, priority);
        shelf.call_threads(&self.0);
    }

    /// What there is of an asset right now. Never waits for loading.
    pub fn get<T: Asset>(&self, handle: Handle<T>) -> State<T> {
        let shelf = self.lock();
        let slot = &shelf.slots[handle.slot as usize];
        let Some(content) = slot.content.as_ref().filter(|_| slot.shown) else { return State::Waiting };
        let value = content.value.clone().downcast().expect("a slot holds what its kind says");
        if content.origin.is_some() { State::Ready(value) } else { State::StandIn(value) }
    }

    /// Hands out the data of a loaded asset: pixels, or vertices and meshlets. Whoever brings it to the graphics card takes
    /// it once; it isn't kept a second time in main memory. `None` when it isn't loaded or was taken.
    pub fn take_data<T: Asset>(&self, handle: Handle<T>) -> Option<Vec<u8>> {
        self.lock().slots[handle.slot as usize].content.as_mut()?.data.take()
    }

    /// Whether an asset and everything it needs is loaded, or known to be missing.
    pub fn is_complete<T: Asset>(&self, handle: Handle<T>) -> bool {
        self.lock().is_complete(handle.slot)
    }

    /// The assets that were loaded, swapped or dropped since the last call with the same `seen`, which starts at 0.
    pub fn changes(&self, seen: &mut u64) -> Vec<AnyHandle> {
        let shelf = self.lock();
        let new =
            shelf.changes.range(*seen + 1..).map(|(_, slot)| AnyHandle::new(shelf.slots[*slot as usize].kind, *slot));
        let new = new.collect();
        *seen = shelf.revision;
        new
    }

    /// Searches these layers from now on.
    ///
    /// Held assets that come from other files there are loaded again and stay as they are until then.
    pub fn mount(&self, layers: Layers) {
        let mut shelf = self.lock();
        shelf.layers = Arc::new(layers);
        shelf.epoch += 1;
        for index in 0..shelf.slots.len() as u32 {
            let slot = &mut shelf.slots[index as usize];
            if slot.holders > 0 {
                shelf.want(index, Priority::Now);
            } else {
                slot.shown = false;
            }
        }
        shelf.call_threads(&self.0);
    }

    /// Looks for loose files that came, went or changed, and loads what depends on them again.
    ///
    /// It lists folders, so it doesn't belong on the thread of the game or the renderer.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't list a folder.
    pub fn refresh(&self) -> Result<(), ReadError> {
        let layers = self.layers();
        self.mount(layers.reread()?);
        Ok(())
    }

    /// The layers that are searched.
    pub fn layers(&self) -> Arc<Layers> {
        self.lock().layers.clone()
    }

    /// Everything that turned out to be missing or broken, in the order of the names.
    pub fn problems(&self) -> Vec<Problem> {
        let shelf = self.lock();
        let problem = |((kind, name), text): (&(AssetKind, Arc<str>), &String)| {
            let slot = shelf.names[*kind as usize].get(name);
            let needs = |other: &&Slot| {
                slot.is_some_and(|slot| other.content.as_ref().is_some_and(|content| content.needs.contains(slot)))
            };
            let mut needed_by: Vec<Box<str>> =
                shelf.slots.iter().filter(needs).map(|other| (*other.name).into()).collect();
            needed_by.sort_unstable();
            Problem { kind: *kind, name: (**name).into(), text: text.clone(), needed_by }
        };
        shelf.problems.iter().map(problem).collect()
    }

    /// Where an asset came from. `None` when it isn't loaded or a stand-in.
    pub fn origin<T: Asset>(&self, handle: Handle<T>) -> Option<Origin> {
        self.lock().slots[handle.slot as usize].content.as_ref()?.origin.clone()
    }

    /// How much is loaded.
    pub fn usage(&self) -> Usage {
        let shelf = self.lock();
        let loaded = shelf.slots.iter().filter(|slot| slot.content.is_some()).count();
        let (bytes, held_bytes, waiting) = (shelf.bytes, shelf.held_bytes, shelf.unfinished);
        Usage { loaded: loaded as u32, bytes, held_bytes, waiting }
    }

    /// Changes how many bytes may be loaded before assets that nobody holds are dropped.
    pub fn set_budget(&self, bytes: u64) {
        let mut shelf = self.lock();
        shelf.budget = bytes;
        shelf.make_room();
    }

    /// Waits until everything that was asked for is loaded, for tools, tests and threads that have nothing else to do. Says
    /// whether it was in time.
    pub fn wait(&self, longest: Duration) -> bool {
        let end = Instant::now() + longest;
        let mut shelf = self.lock();
        while shelf.unfinished > 0 {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            shelf = self.0.load_ended.wait_timeout(shelf, left).expect(UNPOISONED).0;
        }
        true
    }

    fn lock(&self) -> MutexGuard<'_, Shelf> {
        self.0.lock()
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
        let mut shelf = self.assets.lock();
        shelf.release(self.handle.slot);
        shelf.make_room();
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
        self.state.lock().expect(UNPOISONED)
    }

    /// Loads the most urgent asset. Runs on a background thread.
    fn work(shared: &Weak<Self>) {
        // Gone with the last `Assets`: nobody wants the rest.
        let Some(this) = shared.upgrade() else { return };
        let Some(job) = this.lock().next_job() else { return };
        // A panic is a fault of the converter. It costs this asset, not the game.
        let result = catch_unwind(AssertUnwindSafe(|| load(&job)));
        let result = result.unwrap_or_else(|_| Err("the converter failed; the log says where".into()));
        let mut shelf = this.lock();
        shelf.finish(&job, result);
        shelf.call_threads(&this);
        drop(shelf);
        this.load_ended.notify_all();
    }
}

/// Finds, reads and converts an asset. The error says what is missing or broken.
fn load(job: &Job) -> Result<Loaded, String> {
    let converter = Converter::for_kind(job.kind);
    let files = (converter.files)(&job.layers, &job.name).map_err(|missing| format!("there is no {missing}"))?;
    let read = |file: &crate::Found| file.read().map(|bytes| (file.kind(), bytes));
    let contents = files.iter().map(read).collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
    let made = (converter.make)(&job.name, &contents).map_err(|error| format!("{}: {error}", files[0].place()))?;
    let places = files.iter().map(|file| file.place().into_owned()).collect();
    Ok(Loaded { made, origin: Origin { layer: files[0].layer(), places } })
}

impl Shelf {
    /// The slot of a name, which is made when there is none yet.
    fn slot(&mut self, kind: AssetKind, name: &str) -> u32 {
        if let Some(slot) = self.names[kind as usize].get(name) {
            return *slot;
        }
        let name: Arc<str> = name.to_ascii_lowercase().into();
        let new = self.slots.len() as u32;
        let slot = *self.names[kind as usize].entry(name.clone()).or_insert(new);
        if slot == new {
            self.slots.push(Slot {
                kind,
                name,
                holders: 0,
                asked: false,
                activity: Activity::Idle,
                content: None,
                shown: false,
                checked: 0,
                revision: 0,
                last_used: 0,
            });
        }
        slot
    }

    fn hold(&mut self, index: u32, priority: Priority) {
        self.slots[index as usize].holders += 1;
        if self.slots[index as usize].holders == 1 {
            let slot = &self.slots[index as usize];
            if let Some(content) = &slot.content {
                self.unheld.remove(&(slot.last_used, index));
                self.held_bytes += content.bytes;
                for need in content.needs.clone() {
                    self.hold(need, priority);
                }
            }
        }
        self.want(index, priority);
    }

    fn release(&mut self, index: u32) {
        let slot = &mut self.slots[index as usize];
        slot.holders -= 1;
        if slot.holders > 0 {
            return;
        }
        self.clock += 1;
        slot.last_used = self.clock;
        if let Some(content) = &slot.content {
            self.unheld.insert((slot.last_used, index));
            self.held_bytes -= content.bytes;
            for need in content.needs.clone() {
                self.release(need);
            }
        }
    }

    /// Puts a slot into the queue when its content isn't there or may be out of date.
    fn want(&mut self, index: u32, priority: Priority) {
        let slot = &mut self.slots[index as usize];
        let is_current = slot.content.is_some() && slot.checked == self.epoch;
        match slot.activity {
            Activity::Idle if is_current => return,
            Activity::Idle => self.unfinished += 1,
            Activity::Waiting(before) if before >= priority => return,
            Activity::Waiting(_) => {}
            // `finish` looks whether the layers have changed since.
            Activity::Loading => return,
        }
        slot.activity = Activity::Waiting(priority);
        self.queues[priority as usize].push_back(index);
    }

    /// Gives threads something to do, as long as there is more to load than there are threads at it.
    fn call_threads(&mut self, shared: &Arc<Shared>) {
        // The results are nothing; taking them only empties the list.
        while self.requests.take_ready().is_some() {}
        let wanted = self.threads.min(self.queues.iter().map(VecDeque::len).sum());
        while self.helpers < wanted {
            self.helpers += 1;
            let shared = Arc::downgrade(shared);
            self.requests.ask(move || Shared::work(&shared));
        }
    }

    fn next_job(&mut self) -> Option<Job> {
        loop {
            let queue = self.queues.iter().enumerate().rev().find(|(_, queue)| !queue.is_empty());
            let Some((priority, _)) = queue else {
                self.helpers -= 1;
                return None;
            };
            let index = self.queues[priority].pop_front()?;
            let slot = &mut self.slots[index as usize];
            if !matches!(slot.activity, Activity::Waiting(wanted) if wanted as usize == priority) {
                continue;
            }
            if slot.holders == 0 && !slot.asked {
                slot.activity = Activity::Idle;
                self.unfinished -= 1;
                continue;
            }
            slot.activity = Activity::Loading;
            let (kind, name) = (slot.kind, slot.name.clone());
            return Some(Job { slot: index, kind, name, layers: self.layers.clone(), epoch: self.epoch });
        }
    }

    /// Takes the result of a job.
    fn finish(&mut self, job: &Job, result: Result<Loaded, String>) {
        self.helpers -= 1;
        self.unfinished -= 1;
        let slot = &mut self.slots[job.slot as usize];
        slot.activity = Activity::Idle;
        slot.checked = job.epoch;
        let key = (job.kind, job.name.clone());
        match result {
            Ok(Loaded { made, origin }) => {
                self.problems.remove(&key);
                self.set_content(job.slot, made, Some(origin));
            }
            Err(problem) => {
                if self.problems.get(&key) != Some(&problem) {
                    ke_log::warn!("{} {}: {problem}", job.kind, job.name);
                }
                self.problems.insert(key, problem);
                let had =
                    self.slots[job.slot as usize].content.as_ref().is_some_and(|content| content.origin.is_some());
                // A file that is being saved can be unreadable for a moment. What was there before is better than a stand-in.
                if !had {
                    self.set_content(job.slot, (Converter::for_kind(job.kind).stand_in)(), None);
                }
            }
        }
        if job.epoch == self.epoch {
            let slot = &mut self.slots[job.slot as usize];
            slot.shown = true;
            slot.asked = false;
        } else {
            self.want(job.slot, Priority::Now);
        }
        self.make_room();
    }

    fn set_content(&mut self, index: u32, made: Made, origin: Option<Origin>) {
        let Made { bytes, value, data, needs } = made;
        let needs: Vec<u32> = needs.iter().map(|(kind, name)| self.slot(*kind, name)).collect();
        let bytes = (bytes + data.len()) as u64;
        let content = Content { value, data: Some(data), bytes, needs: needs.clone(), origin };
        let slot = &mut self.slots[index as usize];
        let before = slot.content.replace(content);
        let is_held = slot.holders > 0;
        self.bytes += bytes;
        if is_held {
            self.held_bytes += bytes;
            for need in needs {
                self.hold(need, Priority::Now);
            }
        } else {
            self.clock += 1;
            let last_used = std::mem::replace(&mut slot.last_used, self.clock);
            self.unheld.remove(&(last_used, index));
            self.unheld.insert((self.clock, index));
        }
        // After the new needs are held, so that what both have in common stays.
        if let Some(before) = before {
            self.bytes -= before.bytes;
            if is_held {
                self.held_bytes -= before.bytes;
                before.needs.into_iter().for_each(|need| self.release(need));
            }
        }
        self.note_change(index);
    }

    /// Drops what nobody has held for the longest time until the rest fits into the budget.
    fn make_room(&mut self) {
        while self.bytes > self.budget
            && let Some((_, index)) = self.unheld.pop_first()
        {
            let slot = &mut self.slots[index as usize];
            slot.shown = false;
            if let Some(content) = slot.content.take() {
                self.bytes -= content.bytes;
            }
            self.note_change(index);
        }
    }

    fn note_change(&mut self, index: u32) {
        self.revision += 1;
        let slot = &mut self.slots[index as usize];
        self.changes.remove(&slot.revision);
        slot.revision = self.revision;
        self.changes.insert(self.revision, index);
    }

    fn is_complete(&self, index: u32) -> bool {
        let (mut open, mut seen) = (vec![index], BTreeSet::new());
        while let Some(index) = open.pop() {
            let slot = &self.slots[index as usize];
            if slot.checked != self.epoch {
                return false;
            }
            let Some(content) = &slot.content else { return false };
            if seen.insert(index) {
                open.extend(&content.needs);
            }
        }
        true
    }
}
