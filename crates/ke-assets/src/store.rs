//! Converted assets on the disk.
//!
//! A folder holds an **index** and **packs**. A pack is a file of up to 256 MB with the converted assets one after the
//! other, each in two blocks: what the processor reads, and what goes to the graphics card. The index says where the blocks
//! of an asset lie. It only grows: a record is added when an asset was stored, and it carries a check sum, so a crash or a
//! full disk costs the last asset at most.
//!
//! An asset is found by its [`Key`], the hash of the files it was made of and of the converter's version. So a changed file
//! leads to another key, and whoever goes back to the old file finds the old asset. To know the hashes without reading the
//! files, the index also has the hash of every file that was read, with the [`FileStamp`] that its file on the disk had.
//!
//! Blocks of 64 KB or more start at a multiple of 64 KB, others at one of 4 KB. That is how DirectStorage likes to read
//! them, and it could unpack them on the graphics card when [`Packing`] says so. Neither is built yet.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::windows::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use ke_formats::{ResType, Sha256};
use ke_platform::{FileStamp, free_space};
use ke_reflect::{Reflect, binary, hash_bytes};

use crate::asset::{AssetKind, Converter, Entry};

const UNPOISONED: &str = "nothing panics while the store is locked";

/// The first bytes of the index. The number counts up when the layout of the index or the packs changes.
const MARK: &[u8; 16] = b"KE ASSETS     2\n";

const SECTOR: u64 = 4 << 10;
const TILE: u64 = 64 << 10;

/// Names an asset by what it was made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub(crate) struct Key([u8; 16]);

/// The hash of the content of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub(crate) struct ContentHash([u8; 16]);

/// A [`FileStamp`] in the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
struct Stamp {
    drive: u64,
    file: [u8; 16],
    size: u64,
    changed: u64,
}

/// A row of bytes in a pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
struct Block {
    offset: u64,
    /// Its size in the pack.
    size: u64,
    /// The [`hash_bytes`] of what lies in the pack.
    check: u64,
    packing: Packing,
}

/// How the bytes of a block are packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
enum Packing {
    Plain,
}

/// Where an asset lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
struct Place {
    pack: u32,
    info: Block,
    data: Block,
}

/// What the index consists of.
#[derive(Clone, Debug, PartialEq, Reflect)]
enum Record {
    /// An asset was stored.
    Stored {
        key: Key,
        kind: AssetKind,
        /// [`Converter::version`] of its kind.
        version: u64,
        name: Box<str>,
        place: Place,
    },
    /// Its bytes were damaged.
    Lost { key: Key },
    /// The hashes that follow are of files that lie in this one.
    File { path: Box<str>, stamp: Stamp },
    /// The hash of a file: its name and type in the last `File`.
    Hash { name: Box<str>, kind: u16, hash: ContentHash },
}

pub(crate) struct Store {
    folder: PathBuf,
    /// How many bytes the packs may have together.
    budget: u64,
    /// Locked as long as this program may add to the store. Another one then only reads.
    _lock: Option<File>,
    /// Off once a write has failed, so that a full disk is reported once.
    writes: AtomicBool,
    contents: Mutex<Contents>,
    /// The assets that threads are converting right now.
    claimed: Mutex<HashSet<Key>>,
    claim_ended: Condvar,
}

/// Keeps other threads from converting the same asset. See [`Store::claim`].
pub(crate) struct Claim<'store> {
    store: &'store Store,
    key: Key,
}

#[derive(Default)]
struct Contents {
    index: Option<File>,
    entries: HashMap<Key, Stored>,
    /// The newest asset of every name. The older ones are waste, but still found by who goes back to an older file.
    newest: HashMap<(AssetKind, Box<str>), Key>,
    /// How many bytes of every pack are waste.
    waste: HashMap<u32, u64>,
    packs: HashMap<u32, Arc<Pack>>,
    /// The pack that is being filled, and where its next block goes.
    open: u32,
    end: u64,
    /// How many bytes the other packs have.
    closed: u64,
    /// Free places before the end, from their start to theirs. Small blocks go there.
    gaps: Vec<(u64, u64)>,
    files: HashMap<Box<str>, KnownFile>,
    /// What the files on the disk looked like when they were last asked for. Asking takes longer than everything else.
    stamps: HashMap<Box<str>, Option<Stamp>>,
    /// The epoch they are of. The assets count them.
    epoch: u32,
    /// The file that the last hash in the index belongs to.
    last_file: Option<Box<str>>,
}

struct Stored {
    kind: AssetKind,
    name: Box<str>,
    place: Place,
}

struct KnownFile {
    stamp: Stamp,
    hashes: HashMap<(Box<str>, ResType), ContentHash>,
}

/// A file with converted assets. Windows lets only one thread at a time use a handle, so every thread takes its own.
struct Pack {
    path: PathBuf,
    handles: Mutex<Vec<File>>,
}

/// A pack is closed when it has this size.
const PACK_SIZE: u64 = 256 << 20;

/// Nothing is converted ahead of its use on a disk that has less than this left.
const LEFT_TO_OTHERS: u64 = 2 << 30;

/// Less waste isn't worth converting the rest of a pack again.
const WASTE_THAT_COUNTS: u64 = 32 << 20;

impl Key {
    /// Of no asset.
    pub(crate) const NONE: Self = Self([0; 16]);

    /// The key of an asset that a converter makes of files with these types and hashes.
    pub(crate) fn new(kind: AssetKind, files: &[(ResType, ContentHash)]) -> Self {
        let mut bytes = Converter::for_kind(kind).version().to_le_bytes().to_vec();
        for (kind, hash) in files {
            bytes.extend(kind.0.to_le_bytes());
            bytes.extend(hash.0);
        }
        Self(first_half(Sha256::of(&bytes)))
    }
}

impl ContentHash {
    pub(crate) fn of(bytes: &[u8]) -> Self {
        Self(first_half(Sha256::of(bytes)))
    }
}

/// 16 of the 32 bytes are more than enough to tell a few million files apart.
fn first_half(hash: Sha256) -> [u8; 16] {
    hash.0[..16].try_into().expect("a hash has 32 bytes")
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let FileStamp { drive, file, size, changed } = FileStamp::of(path)?;
        Some(Self { drive, file, size, changed })
    }
}

impl Store {
    /// Opens the store in a folder, which is made when there is none.
    ///
    /// Whatever can't be read is left out and converted again.
    pub(crate) fn open(folder: &Path, budget: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let lock = File::options().create(true).truncate(false).write(true).open(folder.join("lock"))?;
        let lock = lock.try_lock().is_ok().then_some(lock);
        let mut contents = Contents::default();
        let is_intact = contents.read(folder);
        let unused = contents.find_packs(folder)?;
        if lock.is_some() {
            contents.tidy(folder, &unused, is_intact, budget)?;
        } else {
            ke_log::info!("another program uses {}; what this one converts is not stored", folder.display());
        }
        Ok(Self {
            folder: folder.into(),
            budget,
            writes: AtomicBool::new(lock.is_some()),
            _lock: lock,
            contents: Mutex::new(contents),
            claimed: Mutex::default(),
            claim_ended: Condvar::new(),
        })
    }

    /// Lets this thread alone convert an asset until the result is dropped. Waits while another one does, so that whoever
    /// comes second finds it stored: an asset can be needed just when it is converted ahead of its use.
    pub(crate) fn claim(&self, key: Key) -> Claim<'_> {
        let mut claimed = self.claimed.lock().expect(UNPOISONED);
        while !claimed.insert(key) {
            claimed = self.claim_ended.wait(claimed).expect(UNPOISONED);
        }
        Claim { store: self, key }
    }

    /// The same for somebody who can't wait long. `None` when the other thread takes its time: it may be one that runs only
    /// when no other program wants its processor.
    pub(crate) fn claim_soon(&self, key: Key) -> Option<Claim<'_>> {
        const LONGEST: Duration = Duration::from_millis(50);
        let claimed = self.claimed.lock().expect(UNPOISONED);
        let (mut claimed, _) =
            self.claim_ended.wait_timeout_while(claimed, LONGEST, |claimed| claimed.contains(&key)).expect(UNPOISONED);
        claimed.insert(key).then(|| Claim { store: self, key })
    }

    pub(crate) fn has(&self, key: Key) -> bool {
        self.lock().entries.contains_key(&key)
    }

    /// Whether there is still room for assets that nobody has asked for yet.
    pub(crate) fn has_room_ahead(&self) -> bool {
        self.writes.load(Ordering::Relaxed)
            && self.lock().size() < ahead_of(self.budget)
            && free_space(&self.folder).is_none_or(|free| free > LEFT_TO_OTHERS)
    }

    /// Reads what the processor needs of an asset. `None` when it isn't stored or damaged.
    pub(crate) fn read_info(&self, key: Key) -> Option<Vec<u8>> {
        let (pack, block) = {
            let contents = self.lock();
            let place = contents.entries.get(&key)?.place;
            (contents.packs.get(&place.pack)?.clone(), place.info)
        };
        pack.read(block).ok().filter(|bytes| hash_bytes(bytes) == block.check)
    }

    /// Reads an asset. `None` when it isn't stored or damaged; then it is forgotten.
    pub(crate) fn read(&self, key: Key) -> Option<Entry> {
        let (pack, place) = {
            let contents = self.lock();
            let place = contents.entries.get(&key)?.place;
            (contents.packs.get(&place.pack).cloned(), place)
        };
        let read = |block: Block| -> io::Result<Vec<u8>> {
            let bytes = pack.as_ref().ok_or(io::ErrorKind::NotFound)?.read(block)?;
            if hash_bytes(&bytes) == block.check { Ok(bytes) } else { Err(io::ErrorKind::InvalidData.into()) }
        };
        match read(place.info).and_then(|info| Ok(Entry { info, data: read(place.data)? })) {
            Ok(entry) => Some(entry),
            Err(error) => {
                ke_log::warn!("a converted asset in {} is damaged and made again: {error}", self.folder.display());
                self.forget(key);
                None
            }
        }
    }

    /// Leaves out an asset whose bytes are no good.
    pub(crate) fn forget(&self, key: Key) {
        let result = self.lock().add(Record::Lost { key });
        self.check(result);
    }

    /// Adds an asset, if this program may and the disk has room.
    pub(crate) fn write(&self, key: Key, kind: AssetKind, name: &str, entry: &Entry) {
        if self.writes.load(Ordering::Relaxed) && !self.has(key) {
            let result = self.try_write(key, kind, name, entry);
            self.check(result);
        }
    }

    fn try_write(&self, key: Key, kind: AssetKind, name: &str, entry: &Entry) -> io::Result<()> {
        let (pack, number, [info, data]) = {
            let mut contents = self.lock();
            if contents.size() + (entry.info.len() + entry.data.len()) as u64 > self.budget {
                return Ok(());
            }
            contents.make_room(&self.folder, entry.data.len() as u64)?;
            let places = [&entry.info, &entry.data].map(|bytes| contents.place(bytes.len() as u64));
            (contents.packs[&contents.open].clone(), contents.open, places)
        };
        // The blocks belong to nobody else, so other threads can write theirs meanwhile.
        pack.write(info, &entry.info)?;
        pack.write(data, &entry.data)?;
        let block = |offset, bytes: &[u8]| Block {
            offset,
            size: bytes.len() as u64,
            check: hash_bytes(bytes),
            packing: Packing::Plain,
        };
        let place = Place { pack: number, info: block(info, &entry.info), data: block(data, &entry.data) };
        let version = Converter::for_kind(kind).version();
        self.lock().add(Record::Stored { key, kind, version, name: name.into(), place })
    }

    /// The hash of a file inside of another on the disk, when it was read before and the outer one hasn't changed since.
    ///
    /// The outer file is looked at once in every epoch.
    pub(crate) fn known_hash(&self, path: &Path, name: &str, kind: ResType) -> Option<ContentHash> {
        let path_text = path.to_string_lossy();
        let (known, epoch) = {
            let contents = self.lock();
            (contents.stamps.get(&*path_text).copied(), contents.epoch)
        };
        let stamp = known.unwrap_or_else(|| {
            let stamp = Stamp::of(path);
            let mut contents = self.lock();
            // When a new epoch has begun meanwhile, the stamp can be from before the change that it began with.
            if contents.epoch == epoch {
                contents.stamps.insert((*path_text).into(), stamp);
            }
            stamp
        })?;
        let contents = self.lock();
        let file = contents.files.get(&*path_text).filter(|file| file.stamp == stamp)?;
        file.hashes.get(&(name.into(), kind)).copied()
    }

    /// Files may have changed when a new epoch begins, so the next question about one looks again.
    pub(crate) fn look_again_in(&self, epoch: u32) {
        let mut contents = self.lock();
        if epoch > contents.epoch {
            contents.epoch = epoch;
            contents.stamps.clear();
        }
    }

    /// Reads a file with `read` and remembers its hash, if the file has a stamp.
    pub(crate) fn hash_while_reading<E>(
        &self,
        path: &Path,
        (name, kind): (&str, ResType),
        read: impl FnOnce() -> Result<Vec<u8>, E>,
    ) -> Result<(ContentHash, Vec<u8>), E> {
        // From before the reading: when the file changes meanwhile, the stamp is an old one and the hash isn't used again.
        let stamp = Stamp::of(path);
        let bytes = read()?;
        let hash = ContentHash::of(&bytes);
        if let Some(stamp) = stamp {
            let mut contents = self.lock();
            let path: Box<str> = path.to_string_lossy().into();
            let is_known = contents.files.get(&path).is_some_and(|file| file.stamp == stamp);
            let mut result = Ok(());
            if !is_known || contents.last_file.as_ref() != Some(&path) {
                result = contents.add(Record::File { path, stamp });
            }
            let result = result.and_then(|()| contents.add(Record::Hash { name: name.into(), kind: kind.0, hash }));
            drop(contents);
            self.check(result);
        }
        Ok((hash, bytes))
    }

    fn check(&self, result: io::Result<()>) {
        if let Err(error) = result
            && self.writes.swap(false, Ordering::Relaxed)
        {
            ke_log::error!("converted assets can't be stored in {} any more: {error}", self.folder.display());
        }
    }

    fn lock(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().expect(UNPOISONED)
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.store.claimed.lock().expect(UNPOISONED).remove(&self.key);
        self.store.claim_ended.notify_all();
    }
}

impl Place {
    fn bytes(self) -> u64 {
        self.info.size + self.data.size
    }
}

impl KnownFile {
    fn new(stamp: Stamp) -> Self {
        Self { stamp, hashes: HashMap::new() }
    }
}

impl Contents {
    /// Reads the index up to the first damaged record. Says whether there was none.
    fn read(&mut self, folder: &Path) -> bool {
        let Ok(index) = fs::read(folder.join("index")) else { return false };
        let Some(mut rest) = index.strip_prefix(MARK) else { return false };
        while let Some((head, content)) = rest.split_first_chunk::<8>() {
            let [length, check] =
                [&head[..4], &head[4..]].map(|word| u32::from_le_bytes(word.try_into().expect("half of 8 bytes")));
            let Some((record, after)) = content.split_at_checked(length as usize) else { break };
            if hash_bytes(record) as u32 != check {
                break;
            }
            let Ok(record) = binary::from_bytes(record) else { break };
            self.apply(record);
            rest = after;
        }
        rest.is_empty()
    }

    /// Takes over what a record says.
    fn apply(&mut self, record: Record) {
        match record {
            Record::Stored { key, kind, version, name, place } => {
                // Nobody will ask for what an older converter has made.
                if version != Converter::for_kind(kind).version() {
                    *self.waste.entry(place.pack).or_default() += place.bytes();
                    return;
                }
                if let Some(older) = self.newest.insert((kind, name.clone()), key)
                    && older != key
                    && let Some(older) = self.entries.get(&older)
                {
                    *self.waste.entry(older.place.pack).or_default() += older.place.bytes();
                }
                self.entries.insert(key, Stored { kind, name, place });
            }
            Record::Lost { key } => {
                if let Some(lost) = self.entries.remove(&key) {
                    *self.waste.entry(lost.place.pack).or_default() += lost.place.bytes();
                }
            }
            Record::File { path, stamp } => {
                let file = self.files.entry(path.clone()).or_insert_with(|| KnownFile::new(stamp));
                if file.stamp != stamp {
                    *file = KnownFile::new(stamp);
                }
                self.last_file = Some(path);
            }
            Record::Hash { name, kind, hash } => {
                if let Some(file) = self.last_file.as_ref().and_then(|path| self.files.get_mut(path)) {
                    file.hashes.insert((name, ResType(kind)), hash);
                }
            }
        }
    }

    /// Finds the files with the assets that the index lists. Gives those that hold nothing, or more waste than anything else.
    fn find_packs(&mut self, folder: &Path) -> io::Result<Vec<PathBuf>> {
        let mut used: HashMap<u32, u64> = HashMap::new();
        for entry in self.newest.values().filter_map(|key| self.entries.get(key)) {
            *used.entry(entry.place.pack).or_default() += entry.place.bytes();
        }
        let mut unused = Vec::new();
        for file in fs::read_dir(folder)? {
            let path = file?.path();
            if path.extension().is_none_or(|extension| extension != "pack") {
                continue;
            }
            let number = path.file_stem().and_then(|name| name.to_str()?.parse::<u32>().ok());
            let is_useful = |number: &u32| {
                let waste = self.waste.get(number).copied().unwrap_or(0);
                used.get(number).is_some_and(|used| *used >= waste || waste < WASTE_THAT_COUNTS)
            };
            match number.filter(is_useful) {
                Some(number) => drop(self.packs.insert(number, Arc::new(Pack::new(path)))),
                None => unused.push(path),
            }
        }
        Ok(unused)
    }

    /// Deletes files that hold nothing of use, and gets ready to add assets.
    fn tidy(&mut self, folder: &Path, unused: &[PathBuf], is_intact: bool, budget: u64) -> io::Result<()> {
        for path in unused {
            ke_log::info!("{} is mostly waste and goes", path.display());
            fs::remove_file(path)?;
        }
        self.drop_oldest(budget)?;
        let before = self.entries.len();
        self.entries.retain(|_, entry| self.packs.contains_key(&entry.place.pack));
        self.newest.retain(|_, key| self.entries.contains_key(key));
        self.last_file = None;
        // What lies behind the last known block is from before a crash.
        self.open = self.packs.keys().max().copied().unwrap_or(0);
        let blocks = self.entries.values().filter(|entry| entry.place.pack == self.open);
        let blocks = blocks.flat_map(|entry| [entry.place.info, entry.place.data]);
        self.end = blocks.map(|block| (block.offset + block.size).next_multiple_of(SECTOR)).max().unwrap_or(0);
        let closed = self.packs.iter().filter(|(number, _)| **number != self.open);
        self.closed = closed.map(|(_, pack)| pack.size()).sum::<io::Result<u64>>()?;
        if !is_intact || before != self.entries.len() {
            self.rewrite(folder)?;
        }
        self.index = Some(File::options().append(true).open(folder.join("index"))?);
        Ok(())
    }

    /// Makes room for what will be asked for: when the packs have nearly used up what they may, the oldest ones go.
    fn drop_oldest(&mut self, budget: u64) -> io::Result<()> {
        let mut size = self.packs.values().map(|pack| pack.size()).sum::<io::Result<u64>>()?;
        if size <= budget - budget / 16 {
            return Ok(());
        }
        let mut numbers: Vec<u32> = self.packs.keys().copied().collect();
        numbers.sort_unstable();
        for number in numbers {
            if size <= ahead_of(budget) {
                break;
            }
            if let Some(pack) = self.packs.remove(&number) {
                ke_log::info!(
                    "{} is the oldest and goes, because converted assets take too much room",
                    pack.path.display()
                );
                size -= pack.size()?;
                fs::remove_file(&pack.path)?;
            }
        }
        Ok(())
    }

    fn rewrite(&self, folder: &Path) -> io::Result<()> {
        let mut index = MARK.to_vec();
        // The newest go last, so that they are the newest again when the index is read.
        let is_newest = |(key, entry): &(&Key, &Stored)| {
            self.newest.get(&(entry.kind, entry.name.clone())).is_some_and(|newest| newest == *key)
        };
        let (newest, older): (Vec<_>, Vec<_>) = self.entries.iter().partition(is_newest);
        for (key, Stored { kind, name, place }) in older.into_iter().chain(newest) {
            let version = Converter::for_kind(*kind).version();
            push(&mut index, &Record::Stored { key: *key, kind: *kind, version, name: name.clone(), place: *place });
        }
        for (path, file) in &self.files {
            push(&mut index, &Record::File { path: path.clone(), stamp: file.stamp });
            for ((name, kind), hash) in &file.hashes {
                push(&mut index, &Record::Hash { name: name.clone(), kind: kind.0, hash: *hash });
            }
        }
        // The old index stays whole until the new one is.
        let new = folder.join("index.new");
        fs::write(&new, index)?;
        fs::rename(new, folder.join("index"))
    }

    /// Notes something here and in the index.
    fn add(&mut self, record: Record) -> io::Result<()> {
        let result = self.append(&record);
        self.apply(record);
        result
    }

    fn append(&mut self, record: &Record) -> io::Result<()> {
        let Some(index) = &mut self.index else { return Ok(()) };
        let mut bytes = Vec::new();
        push(&mut bytes, record);
        index.write_all(&bytes)
    }

    /// How many bytes all packs have.
    fn size(&self) -> u64 {
        self.closed + self.end
    }

    /// Starts a new pack when the open one is full.
    fn make_room(&mut self, folder: &Path, size: u64) -> io::Result<()> {
        if self.end > 0 && self.end + size > PACK_SIZE {
            if self.packs.contains_key(&self.open) {
                self.closed += self.end;
                self.open += 1;
            }
            (self.end, self.gaps) = (0, Vec::new());
        }
        if !self.packs.contains_key(&self.open) {
            let path = folder.join(format!("{:04}.pack", self.open));
            File::create(&path)?;
            self.packs.insert(self.open, Arc::new(Pack::new(path)));
        }
        Ok(())
    }

    /// Finds a place for a block in the open pack.
    fn place(&mut self, size: u64) -> u64 {
        let size = size.next_multiple_of(SECTOR);
        if size < TILE
            && let Some(gap) = self.gaps.iter_mut().find(|(start, end)| end - start >= size)
        {
            let start = gap.0;
            gap.0 += size;
            return start;
        }
        let start = if size < TILE { self.end } else { self.end.next_multiple_of(TILE) };
        if start > self.end {
            self.gaps.push((self.end, start));
        }
        self.end = start + size;
        start
    }
}

/// Adds a record to the bytes of an index: its length, its check sum, itself.
fn push(index: &mut Vec<u8>, record: &Record) {
    let bytes = binary::to_bytes(record);
    index.extend((bytes.len() as u32).to_le_bytes());
    index.extend((hash_bytes(&bytes) as u32).to_le_bytes());
    index.extend(bytes);
}

/// How much of what the packs may have is for assets that nobody has asked for yet. The rest is for those that somebody has.
fn ahead_of(budget: u64) -> u64 {
    budget - budget / 8
}

impl Pack {
    fn new(path: PathBuf) -> Self {
        Self { path, handles: Mutex::default() }
    }

    fn size(&self) -> io::Result<u64> {
        Ok(fs::metadata(&self.path)?.len())
    }

    fn read(&self, block: Block) -> io::Result<Vec<u8>> {
        // An empty block may lie behind the end of the file.
        if block.size == 0 {
            return Ok(Vec::new());
        }
        self.with_handle(|file| {
            // A damaged index can't ask for more than there is.
            if block.offset.checked_add(block.size).is_none_or(|end| end > file.metadata().map_or(0, |file| file.len()))
            {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let mut bytes = vec![0; block.size as usize];
            let mut done = 0;
            while done < bytes.len() {
                match file.seek_read(&mut bytes[done..], block.offset + done as u64)? {
                    0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                    count => done += count,
                }
            }
            Ok(bytes)
        })
    }

    fn write(&self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.with_handle(|file| {
            let mut done = 0;
            while done < bytes.len() {
                done += file.seek_write(&bytes[done..], offset + done as u64)?;
            }
            Ok(())
        })
    }

    fn with_handle<T>(&self, work: impl FnOnce(&File) -> io::Result<T>) -> io::Result<T> {
        let idle = self.handles.lock().expect(UNPOISONED).pop();
        let file = match idle {
            Some(file) => file,
            None => File::options().read(true).write(true).open(&self.path)?,
        };
        let result = work(&file);
        self.handles.lock().expect(UNPOISONED).push(file);
        result
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    /// A store in a folder of its own, which is deleted at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("ke-assets-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn open(&self) -> Store {
            self.open_with(1 << 40)
        }

        fn open_with(&self, budget: u64) -> Store {
            Store::open(&self.0, budget).expect("the temporary folder can be written")
        }

        fn packs(&self) -> usize {
            let files = fs::read_dir(&self.0).expect("the store is a folder");
            files
                .filter(|file| file.as_ref().is_ok_and(|file| file.path().extension().is_some_and(|e| e == "pack")))
                .count()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn key(number: u8) -> Key {
        Key([number; 16])
    }

    fn entry(number: u8, info: usize, data: usize) -> Entry {
        Entry { info: vec![number; info], data: vec![number; data] }
    }

    #[test]
    fn large_blocks_start_at_multiples_of_64_kb_and_small_ones_fill_the_gaps() {
        let folder = Folder::new("blocks");
        let store = folder.open();
        let sizes = [(100, 70_000), (5000, 0), (300, 300), (60_000, 65_536), (10, 200_000), (20_000, 20_000)];
        for (number, (info, data)) in (1..).zip(sizes) {
            store.write(key(number), AssetKind::Texture, &number.to_string(), &entry(number, info, data));
        }
        let mut blocks = Vec::new();
        for (number, (info, data)) in (1..).zip(sizes) {
            assert_eq!(store.read(key(number)), Some(entry(number, info, data)));
            let place = store.lock().entries[&key(number)].place;
            blocks.extend([place.info, place.data]);
        }
        blocks.retain(|block| block.size > 0);
        blocks.sort_by_key(|block| block.offset);
        assert!(blocks.iter().all(|block| block.offset % if block.size < TILE { SECTOR } else { TILE } == 0));
        assert!(blocks.is_sorted_by(|one, next| one.offset + one.size <= next.offset), "no two share a byte");
        let end = blocks.last().map(|block| block.offset + block.size);
        assert_eq!(end, Some(5 * TILE + 200_000), "{blocks:?}");
    }

    #[test]
    fn older_assets_stay_until_they_are_most_of_a_pack() {
        const LARGE: usize = 8 << 20;
        let folder = Folder::new("waste");
        let write = |numbers: std::ops::RangeInclusive<u8>| {
            let store = folder.open();
            for number in numbers {
                store.write(key(number), AssetKind::Model, "changing", &entry(number, 10, LARGE));
            }
        };
        write(1..=3);
        let store = folder.open();
        assert!((1..=3).all(|number| store.has(key(number))), "whoever goes back to an older file finds its asset");
        drop(store);
        write(4..=6);
        let store = folder.open();
        assert!(!(1..=6).any(|number| store.has(key(number))));
        assert_eq!(folder.packs(), 0);
        store.write(key(6), AssetKind::Model, "changing", &entry(6, 10, LARGE));
        drop(store);
        assert_eq!(folder.open().read(key(6)), Some(entry(6, 10, LARGE)));
    }

    #[test]
    fn a_full_pack_is_followed_by_the_next() {
        let folder = Folder::new("packs");
        let half = PACK_SIZE as usize / 2 + 1;
        let store = folder.open();
        for number in 1..=2 {
            store.write(key(number), AssetKind::Texture, &number.to_string(), &entry(number, 1, half));
        }
        assert_eq!(folder.packs(), 2);
        assert!((1..=2).all(|number| store.read(key(number)).is_some_and(|entry| entry.data[half - 1] == number)));
    }

    #[test]
    fn a_hash_counts_as_long_as_its_file_stays_the_same() {
        let folder = Folder::new("hashes");
        let store = folder.open();
        let [file, other] = ["game.bif", "other.bif"].map(|name| folder.0.join(name));
        let write =
            |file: &Path, content: &[u8]| fs::write(file, content).expect("the temporary folder can be written");
        write(&file, b"archive");
        write(&other, b"archive");
        let start = Instant::now();
        while [&file, &other].iter().any(|file| Stamp::of(file).is_none()) {
            assert!(start.elapsed() < Duration::from_secs(60), "the files never get a stamp");
            thread::sleep(Duration::from_millis(50));
        }
        let known = |store: &Store, file: &Path, kind| store.known_hash(file, "wall", kind);
        assert_eq!(known(&store, &file, ResType::TGA), None);
        let read = || io::Result::Ok(b"picture".to_vec());
        let (hash, bytes) = store.hash_while_reading(&file, ("wall", ResType::TGA), read).expect("nothing fails");
        assert_eq!((hash, &bytes[..]), (ContentHash::of(b"picture"), &b"picture"[..]));
        assert_eq!(known(&store, &file, ResType::TGA), Some(hash));
        assert_eq!(known(&store, &file, ResType::TXI), None);
        drop(store);
        let store = folder.open();
        assert_eq!(known(&store, &file, ResType::TGA), Some(hash), "also at the next start");
        write(&file, b"another");
        store.look_again_in(1);
        assert_eq!(known(&store, &file, ResType::TGA), None);

        let result = store.hash_while_reading(&other, ("wall", ResType::TGA), || {
            write(&other, b"another");
            store.look_again_in(2);
            read()
        });
        result.expect("nothing fails");
        assert_eq!(known(&store, &other, ResType::TGA), None, "it changed while it was read");
    }

    #[test]
    fn the_packs_never_take_more_than_they_may() {
        const BUDGET: u64 = 1 << 20;
        let folder = Folder::new("budget");
        let store = folder.open_with(BUDGET);
        let write = |store: &Store, number| {
            store.write(key(number), AssetKind::Texture, &number.to_string(), &entry(number, 0, 64 << 10));
        };
        assert!(store.has_room_ahead());
        (1..=14).for_each(|number| write(&store, number));
        assert!(!store.has_room_ahead(), "the rest is for what somebody needs");
        (15..=20).for_each(|number| write(&store, number));
        assert_eq!((1..=20).filter(|number| store.has(key(*number))).count(), 16);
        drop(store);
        // The only pack is the oldest one, too.
        let store = folder.open_with(BUDGET);
        assert_eq!(folder.packs(), 0);
        assert!(!store.has(key(1)) && store.has_room_ahead());
        write(&store, 1);
        drop(store);
        assert!(folder.open_with(BUDGET).has(key(1)), "there is room for it now");
    }

    #[test]
    fn who_is_in_a_hurry_does_not_wait_for_a_slow_thread() {
        let folder = Folder::new("hurry");
        let store = folder.open();
        let slow = store.claim(key(1));
        assert!(store.claim_soon(key(1)).is_none());
        drop(slow);
        let quick = store.claim_soon(key(1));
        assert!(quick.is_some() && store.claim_soon(key(1)).is_none());
    }

    #[test]
    fn what_one_thread_converts_others_wait_for() {
        let folder = Folder::new("claims");
        let store = folder.open();
        let conversions = AtomicU32::new(0);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let _claim = store.claim(key(1));
                    if !store.has(key(1)) {
                        conversions.fetch_add(1, Ordering::Relaxed);
                        // Long enough for the others to come.
                        thread::sleep(Duration::from_millis(50));
                        store.write(key(1), AssetKind::Texture, "wall", &entry(1, 10, 10));
                    }
                });
            }
        });
        assert_eq!(conversions.into_inner(), 1);
    }
}
