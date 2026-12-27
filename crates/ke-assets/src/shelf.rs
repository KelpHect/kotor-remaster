use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::AnyHandle;
use crate::asset::{AnyAsset, AssetKind, Converter, Needs};
use crate::assets::{Listing, Origin, Priority, Problem, Progress, Usage};
use crate::layers::Layers;
use crate::load::{Fault, Loaded};
use crate::store::Key;

/// What is known of all assets, and what is to be done. [`Assets`](crate::Assets) keeps it behind a lock, so nothing here takes
/// long.
pub(crate) struct Shelf {
    layers: Arc<Layers>,
    /// Counts how often the layers changed.
    epoch: u32,
    names: [HashMap<Arc<str>, u32>; AssetKind::COUNT],
    slots: Vec<Slot>,
    /// The slot of every change that wasn't followed by a later one of the same slot, by its revision.
    changes: BTreeMap<u64, u32>,
    revision: u64,
    /// By priority. A slot that has got another priority or was loaded since is skipped.
    queues: [VecDeque<u32>; 3],
    /// What is converted ahead of its use.
    ahead: VecDeque<(AssetKind, Arc<str>)>,
    /// What is converted before that, because it is needed next, with the layers in which it will be found then.
    next: VecDeque<(AssetKind, Arc<str>, Arc<Layers>)>,
    /// Everything that has been in `next` since it was filled.
    listed: HashSet<(AssetKind, Arc<str>)>,
    /// How many of all these are being converted, and how many may be at once.
    preparing: usize,
    converters: usize,
    /// Whether a thread should open the store.
    opens_store: bool,
    threads: usize,
    /// Threads that were called and haven't ended their job.
    helpers: usize,
    problems: BTreeMap<(AssetKind, Arc<str>), String>,
    /// Loaded assets that nobody holds, the longest unused first.
    unheld: BTreeSet<(u64, u32)>,
    clock: u64,
    budget: u64,
    usage: Usage,
}

/// What is known of one asset.
struct Slot {
    kind: AssetKind,
    name: Arc<str>,
    /// Those that hold it, and the held assets that need it.
    holders: u32,
    /// Somebody wants it without holding it.
    asked: bool,
    activity: Activity,
    content: Option<Content>,
    /// Whether the content can be seen. Not when nobody held it while the layers changed, until it was compared with the
    /// files.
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
    source: Option<(Key, Origin)>,
}

/// Something for a thread to do.
pub(crate) enum Job {
    /// Load an asset. `known` is the key of what the slot has now.
    Load {
        slot: u32,
        kind: AssetKind,
        name: Arc<str>,
        known: Option<Key>,
        priority: Priority,
        layers: Arc<Layers>,
        epoch: u32,
    },
    /// Convert an asset ahead of its use. When it is needed next, so is what it needs.
    Prepare { kind: AssetKind, name: Arc<str>, layers: Arc<Layers>, epoch: u32, is_next: bool },
    /// Nothing, but the first job opens the store.
    OpenStore,
}

/// What came of a [`Job`].
pub(crate) enum Outcome {
    Loaded(Box<Loaded>),
    /// The slot has the right content.
    Unchanged,
    Prepared {
        /// Whether it was converted. Otherwise it was in the store.
        is_new: bool,
        /// What it needs, when somebody wants to know.
        needs: Needs,
    },
    /// The store takes nothing more ahead of its use.
    Full,
    Faulty(Fault),
}

impl Job {
    /// The epoch it was given in.
    pub(crate) fn epoch(&self) -> u32 {
        match self {
            Self::Load { epoch, .. } | Self::Prepare { epoch, .. } => *epoch,
            Self::OpenStore => 0,
        }
    }
}

impl Shelf {
    pub(crate) fn new(layers: Layers, threads: usize, budget: u64) -> Self {
        Self {
            layers: Arc::new(layers),
            epoch: 0,
            names: Default::default(),
            slots: Vec::new(),
            changes: BTreeMap::new(),
            revision: 0,
            queues: Default::default(),
            ahead: VecDeque::new(),
            next: VecDeque::new(),
            listed: HashSet::new(),
            preparing: 0,
            // One thread always stays free for what is urgent.
            converters: threads.saturating_sub(1).max(1),
            opens_store: false,
            threads,
            helpers: 0,
            problems: BTreeMap::new(),
            unheld: BTreeSet::new(),
            clock: 0,
            budget,
            usage: Usage::default(),
        }
    }

    /// The slot of a name, which is made when there is none yet.
    pub(crate) fn slot(&mut self, kind: AssetKind, name: &str) -> u32 {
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

    pub(crate) fn name(&self, index: u32) -> Arc<str> {
        self.slots[index as usize].name.clone()
    }

    pub(crate) fn layers(&self) -> Arc<Layers> {
        self.layers.clone()
    }

    pub(crate) fn usage(&self) -> Usage {
        self.usage
    }

    /// The asset, and whether it is a stand-in.
    pub(crate) fn shown(&self, index: u32) -> Option<(AnyAsset, bool)> {
        let slot = &self.slots[index as usize];
        let content = slot.content.as_ref().filter(|_| slot.shown)?;
        Some((content.value.clone(), content.source.is_none()))
    }

    pub(crate) fn origin(&self, index: u32) -> Option<Origin> {
        let (_, origin) = self.slots[index as usize].content.as_ref()?.source.as_ref()?;
        Some(origin.clone())
    }

    pub(crate) fn take_data(&mut self, index: u32) -> Option<Vec<u8>> {
        self.slots[index as usize].content.as_mut()?.data.take()
    }

    pub(crate) fn changes(&self, seen: &mut u64) -> Vec<AnyHandle> {
        let new = self.changes.range(*seen + 1..);
        let new = new.map(|(_, slot)| AnyHandle::new(self.slots[*slot as usize].kind, *slot)).collect();
        *seen = self.revision;
        new
    }

    pub(crate) fn problems(&self) -> Vec<Problem> {
        let problem = |((kind, name), text): (&(AssetKind, Arc<str>), &String)| {
            let slot = self.names[*kind as usize].get(name);
            let needs = |other: &&Slot| {
                slot.is_some_and(|slot| other.content.as_ref().is_some_and(|content| content.needs.contains(slot)))
            };
            let needed_by: BTreeSet<Box<str>> =
                self.slots.iter().filter(needs).map(|other| (*other.name).into()).collect();
            Problem {
                kind: *kind,
                name: (**name).into(),
                text: text.clone(),
                needed_by: needed_by.into_iter().collect(),
            }
        };
        self.problems.iter().map(problem).collect()
    }

    /// These assets and all that they are known to need.
    pub(crate) fn list(&self, indices: impl Iterator<Item = u32>) -> Vec<Listing> {
        let (mut open, mut seen) = (indices.collect::<Vec<u32>>(), BTreeSet::new());
        while let Some(index) = open.pop() {
            if seen.insert(index)
                && let Some(content) = &self.slots[index as usize].content
            {
                open.extend(&content.needs);
            }
        }
        let listing = |index: u32| {
            let slot = &self.slots[index as usize];
            let content = slot.content.as_ref().filter(|_| slot.shown);
            let origin = content.and_then(|content| Some(content.source.as_ref()?.1.clone()));
            Listing {
                kind: slot.kind,
                name: (*slot.name).into(),
                progress: match content {
                    None => Progress::Waiting,
                    Some(_) if origin.is_none() => Progress::StandIn,
                    Some(_) => Progress::Ready,
                },
                bytes: content.map_or(0, |content| content.bytes),
                origin,
            }
        };
        let mut list: Vec<Listing> = seen.into_iter().map(listing).collect();
        list.sort_unstable();
        list
    }

    pub(crate) fn is_complete(&self, index: u32) -> bool {
        let (mut open, mut seen) = (vec![index], BTreeSet::new());
        while let Some(index) = open.pop() {
            let slot = &self.slots[index as usize];
            let Some(content) = slot.content.as_ref().filter(|_| slot.checked == self.epoch) else { return false };
            if seen.insert(index) {
                open.extend(&content.needs);
            }
        }
        true
    }

    pub(crate) fn hold(&mut self, index: u32, priority: Priority) {
        let slot = &mut self.slots[index as usize];
        slot.holders += 1;
        if slot.holders == 1
            && let Some(content) = &slot.content
        {
            self.unheld.remove(&(slot.last_used, index));
            self.usage.held_bytes += content.bytes;
            for need in content.needs.clone() {
                self.hold(need, priority);
            }
        }
        self.want(index, priority);
    }

    pub(crate) fn release(&mut self, index: u32) {
        self.let_go(index);
        self.make_room();
    }

    fn let_go(&mut self, index: u32) {
        let slot = &mut self.slots[index as usize];
        slot.holders -= 1;
        if slot.holders > 0 {
            return;
        }
        self.clock += 1;
        slot.last_used = self.clock;
        if let Some(content) = &slot.content {
            self.unheld.insert((slot.last_used, index));
            self.usage.held_bytes -= content.bytes;
            for need in content.needs.clone() {
                self.let_go(need);
            }
        }
    }

    pub(crate) fn ask(&mut self, index: u32, priority: Priority) {
        self.slots[index as usize].asked = true;
        self.want(index, priority);
    }

    /// Puts a slot into the queue when its content isn't there or may be out of date.
    fn want(&mut self, index: u32, priority: Priority) {
        let slot = &mut self.slots[index as usize];
        match slot.activity {
            Activity::Idle if slot.content.is_some() && slot.checked == self.epoch => return,
            Activity::Idle => self.usage.waiting += 1,
            Activity::Waiting(before) if before >= priority => return,
            Activity::Waiting(_) => {}
            // `finish` looks whether the layers have changed since.
            Activity::Loading => return,
        }
        slot.activity = Activity::Waiting(priority);
        self.queues[priority as usize].push_back(index);
    }

    pub(crate) fn restore_data(&mut self, index: u32) {
        let slot = &mut self.slots[index as usize];
        if let Some(content) = &mut slot.content {
            content.source = content.source.take().map(|(_, origin)| (Key::NONE, origin));
            slot.checked = self.epoch.wrapping_sub(1);
            slot.asked = true;
            self.want(index, Priority::Now);
        }
    }

    pub(crate) fn mount(&mut self, layers: Layers) {
        self.layers = Arc::new(layers);
        self.epoch += 1;
        for index in 0..self.slots.len() as u32 {
            let slot = &mut self.slots[index as usize];
            if slot.holders > 0 {
                self.want(index, Priority::Now);
            } else {
                slot.shown = false;
            }
        }
    }

    pub(crate) fn convert_ahead(&mut self, assets: VecDeque<(AssetKind, Arc<str>)>) {
        self.ahead = assets;
        self.count_conversions();
    }

    pub(crate) fn convert_next(&mut self, assets: Vec<(AssetKind, Arc<str>, Arc<Layers>)>) {
        (self.next, self.listed) = Default::default();
        assets.into_iter().for_each(|asset| self.add_next(asset));
        self.count_conversions();
    }

    fn add_next(&mut self, asset: (AssetKind, Arc<str>, Arc<Layers>)) {
        if self.listed.insert((asset.0, asset.1.clone())) {
            self.next.push_back(asset);
        }
    }

    pub(crate) fn set_converters(&mut self, count: usize) {
        self.converters = count.min(self.threads.saturating_sub(1)).max(1);
    }

    fn count_conversions(&mut self) {
        self.usage.to_convert = (self.next.len() + self.ahead.len() + self.preparing) as u32;
    }

    pub(crate) fn open_store(&mut self) {
        self.opens_store = true;
    }

    /// Says how many more threads to call. They have to come and ask for the [`next_job`](Self::next_job).
    pub(crate) fn take_helpers(&mut self) -> usize {
        let conversions = (self.next.len() + self.ahead.len()).min(self.converters.saturating_sub(self.preparing));
        let jobs = self.queues.iter().map(VecDeque::len).sum::<usize>()
            + conversions
            + self.preparing
            + usize::from(self.opens_store);
        let more = self.threads.min(jobs).saturating_sub(self.helpers);
        self.helpers += more;
        more
    }

    /// Forgets what is to be done.
    pub(crate) fn close(&mut self) {
        self.queues = Default::default();
        (self.next, self.ahead) = Default::default();
    }

    pub(crate) fn next_job(&mut self) -> Option<Job> {
        while let Some(queue) = self.queues.iter_mut().rev().find(|queue| !queue.is_empty()) {
            let Some(index) = queue.pop_front() else { break };
            let slot = &mut self.slots[index as usize];
            let Activity::Waiting(priority) = slot.activity else { continue };
            if slot.holders == 0 && !slot.asked {
                slot.activity = Activity::Idle;
                self.usage.waiting -= 1;
                continue;
            }
            slot.activity = Activity::Loading;
            let known = slot.content.as_ref().and_then(|content| Some(content.source.as_ref()?.0));
            let (kind, name, layers) = (slot.kind, slot.name.clone(), self.layers.clone());
            return Some(Job::Load { slot: index, kind, name, known, priority, layers, epoch: self.epoch });
        }
        if self.preparing < self.converters {
            let next = self.next.pop_front();
            let is_next = next.is_some();
            let ahead = || self.ahead.pop_front().map(|(kind, name)| (kind, name, self.layers.clone()));
            if let Some((kind, name, layers)) = next.or_else(ahead) {
                self.preparing += 1;
                return Some(Job::Prepare { kind, name, layers, epoch: self.epoch, is_next });
            }
        }
        if std::mem::take(&mut self.opens_store) {
            return Some(Job::OpenStore);
        }
        self.helpers -= 1;
        None
    }

    pub(crate) fn finish(&mut self, job: Job, outcome: Outcome) {
        self.helpers -= 1;
        match (&job, &outcome) {
            (_, Outcome::Loaded(loaded)) if !loaded.is_new => self.usage.from_store += 1,
            (_, Outcome::Loaded(_) | Outcome::Prepared { is_new: true, .. }) => self.usage.converted += 1,
            _ => {}
        }
        match job {
            Job::OpenStore => {}
            Job::Prepare { kind, name, layers, .. } => {
                self.preparing -= 1;
                match &outcome {
                    Outcome::Full => (self.next, self.ahead) = Default::default(),
                    Outcome::Prepared { needs, .. } => {
                        needs.iter().for_each(|(kind, name)| self.add_next((*kind, (**name).into(), layers.clone())));
                    }
                    _ => {}
                }
                self.count_conversions();
                self.note_problem((kind, name), &outcome);
            }
            Job::Load { slot, kind, name, priority, epoch, .. } => {
                self.usage.waiting -= 1;
                self.note_problem((kind, name), &outcome);
                self.finish_loading(slot, priority, epoch, outcome);
                self.make_room();
            }
        }
    }

    /// Lists and logs a problem the first time, and forgets one that is solved.
    fn note_problem(&mut self, key: (AssetKind, Arc<str>), outcome: &Outcome) {
        let Outcome::Faulty(fault) = outcome else {
            self.problems.remove(&key);
            return;
        };
        let text = fault.to_string();
        if self.problems.get(&key) != Some(&text) {
            ke_log::warn!("{} {}: {text}", key.0, key.1);
            self.problems.insert(key, text);
        }
    }

    fn finish_loading(&mut self, index: u32, priority: Priority, epoch: u32, outcome: Outcome) {
        let slot = &mut self.slots[index as usize];
        slot.activity = Activity::Idle;
        slot.checked = epoch;
        let has_real_content = slot.content.as_ref().is_some_and(|content| content.source.is_some());
        let converter = Converter::for_kind(slot.kind);
        match outcome {
            Outcome::Loaded(loaded) => {
                let Loaded { key, value, needs, info_bytes, data, origin, .. } = *loaded;
                let needs = needs.iter().map(|(kind, name)| self.slot(*kind, name)).collect();
                let bytes = (info_bytes + data.len()) as u64;
                let data = Some(data).filter(|data| !data.is_empty());
                let content = Content { value, data, bytes, needs, source: Some((key, origin)) };
                self.set_content(index, content, priority);
            }
            // A file that is being saved can be unreadable for a moment. What was there before is better than a stand-in.
            Outcome::Faulty(Fault::Broken(_)) if has_real_content => {}
            Outcome::Faulty(_) => {
                let (value, data) = (converter.stand_in)();
                let bytes = data.len() as u64;
                let data = Some(data).filter(|data| !data.is_empty());
                self.set_content(index, Content { value, data, bytes, needs: Vec::new(), source: None }, priority);
            }
            Outcome::Unchanged | Outcome::Prepared { .. } | Outcome::Full => {
                if !slot.shown {
                    self.note_change(index);
                }
            }
        }
        if epoch == self.epoch {
            let slot = &mut self.slots[index as usize];
            slot.shown = true;
            slot.asked = false;
        } else {
            self.want(index, Priority::Now);
        }
    }

    fn set_content(&mut self, index: u32, content: Content, priority: Priority) {
        let (bytes, needs) = (content.bytes, content.needs.clone());
        let slot = &mut self.slots[index as usize];
        let (is_held, is_asked) = (slot.holders > 0, slot.asked);
        let before = slot.content.replace(content);
        self.usage.bytes += bytes;
        self.usage.loaded += u32::from(before.is_none());
        if is_held {
            self.usage.held_bytes += bytes;
            needs.into_iter().for_each(|need| self.hold(need, priority));
        } else {
            self.clock += 1;
            let last_used = std::mem::replace(&mut slot.last_used, self.clock);
            self.unheld.remove(&(last_used, index));
            self.unheld.insert((self.clock, index));
            if is_asked {
                needs.into_iter().for_each(|need| self.ask(need, priority));
            }
        }
        // After the new needs are held, so that what both have in common stays.
        if let Some(before) = before {
            self.usage.bytes -= before.bytes;
            if is_held {
                self.usage.held_bytes -= before.bytes;
                before.needs.into_iter().for_each(|need| self.let_go(need));
            }
        }
        self.note_change(index);
    }

    pub(crate) fn set_budget(&mut self, bytes: u64) {
        self.budget = bytes;
        self.make_room();
    }

    /// Drops what nobody has held for the longest time until the rest fits into the budget.
    fn make_room(&mut self) {
        while self.usage.bytes > self.budget
            && let Some((_, index)) = self.unheld.pop_first()
        {
            let slot = &mut self.slots[index as usize];
            slot.shown = false;
            if let Some(content) = slot.content.take() {
                self.usage.bytes -= content.bytes;
                self.usage.loaded -= 1;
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
}
