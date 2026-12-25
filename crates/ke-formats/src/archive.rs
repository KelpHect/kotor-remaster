use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::storage::Storage;
use crate::{ReadError, Reader, ResId, ResType, Result, StoredName};

/// How many resources the games can address in one file: they use 14 bits of a resource's number (K1 0x0040e640).
pub(crate) const MAX_RESOURCES: usize = 0x4000;

/// The kind of an [`Archive`], by the first four bytes of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArchiveKind {
    /// `.erf`: texture packs, patches, conversations of K2.
    Erf,
    /// `.mod`, and also `.sav`: the games write saves with this signature.
    Mod,
    /// A save written by another tool.
    Sav,
    /// `.hak`.
    Hak,
    /// `.rim`: areas and the resources that stay loaded.
    Rim,
}

impl ArchiveKind {
    const ALL: [Self; 5] = [Self::Erf, Self::Mod, Self::Sav, Self::Hak, Self::Rim];

    /// The name of the format in errors.
    fn format(self) -> &'static str {
        if self == Self::Rim { "RIM" } else { "ERF" }
    }

    pub(crate) fn signature(self) -> &'static [u8; 4] {
        match self {
            Self::Erf => b"ERF ",
            Self::Mod => b"MOD ",
            Self::Sav => b"SAV ",
            Self::Hak => b"HAK ",
            Self::Rim => b"RIM ",
        }
    }
}

/// The fields of an ERF header that say nothing about the contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ErfStamp {
    /// Years since 1900 on the day the file was written.
    pub year: u32,
    /// Days since the first of January.
    pub day: u32,
    /// The number of a text that describes the archive. The shipped files have garbage here.
    pub description: u32,
}

/// One resource in an [`Archive`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name and type.
    pub id: ResId,
    /// Its name as the archive spells it.
    pub name: StoredName,
    /// Its size in bytes.
    pub size: u32,
    offset: u32,
}

/// A file that holds resources: `.erf`, `.mod`, `.sav`, `.hak` or `.rim`.
///
/// Opening it reads the list of resources. Each resource is read from the disk when it is asked for, from any thread.
#[derive(Debug)]
pub struct Archive {
    storage: Storage,
    kind: ArchiveKind,
    stamp: ErfStamp,
    entries: Vec<Entry>,
    index: HashMap<ResId, u32>,
}

impl Archive {
    /// Opens a file and reads its list of resources.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read, isn't an archive, or is damaged or cut off.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ReadError> {
        Self::list(Storage::open(path.as_ref())?)
    }

    /// Opens an archive that lies in memory. Errors call it `name`.
    ///
    /// # Errors
    ///
    /// Fails when the bytes aren't an archive, or are damaged or cut off.
    pub fn from_bytes(name: impl Into<PathBuf>, bytes: Vec<u8>) -> Result<Self, ReadError> {
        Self::list(Storage::in_memory(name.into(), bytes))
    }

    /// Opens an archive that is a resource of this one, such as the state of an area in a saved game.
    ///
    /// # Errors
    ///
    /// Fails when the resource isn't an archive, or is damaged.
    pub fn open_inner(&self, entry: &Entry) -> Result<Self, ReadError> {
        Self::list(self.storage.part(entry.id.to_string(), entry.offset, entry.size))
    }

    fn list(storage: Storage) -> Result<Self, ReadError> {
        let damaged = |error| storage.damaged(error);
        let head = storage.read(0, Header::SIZE)?;
        let header = Header::parse(&head).map_err(damaged)?;
        let names = storage.read(header.names, header.names_size())?;
        let places = storage.read(header.places, header.places_size())?;
        let entries = header.entries(&names, &places, storage.length()).map_err(damaged)?;
        let index = first_of_each(entries.iter().map(|entry| entry.id));
        Ok(Self { kind: header.kind, stamp: header.stamp, entries, index, storage })
    }

    /// What kind of archive it is.
    pub fn kind(&self) -> ArchiveKind {
        self.kind
    }

    /// The other fields of the header; zeros for a RIM.
    pub fn stamp(&self) -> ErfStamp {
        self.stamp
    }

    /// The path it was opened by.
    pub fn path(&self) -> &Path {
        self.storage.path()
    }

    /// All its resources, in the order of the file.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The resource `id`. When the file lists it twice, the first one counts, as in the games (K1 0x0040e990).
    pub fn find(&self, id: ResId) -> Option<&Entry> {
        self.position(id).map(|index| &self.entries[index as usize])
    }

    pub(crate) fn position(&self, id: ResId) -> Option<u32> {
        self.index.get(&id).copied()
    }

    /// The bytes of a resource of this archive.
    ///
    /// # Errors
    ///
    /// Fails when Windows can't read the file.
    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>, ReadError> {
        self.storage.read(entry.offset, entry.size.into())
    }
}

/// Maps every id to its first place in a list. Resources without a name can't be found, as in the games.
pub(crate) fn first_of_each(ids: impl Iterator<Item = ResId>) -> HashMap<ResId, u32> {
    let mut index = HashMap::with_capacity(ids.size_hint().0);
    for (id, place) in ids.zip(0..) {
        if !id.name.is_empty() {
            index.entry(id).or_insert(place);
        }
    }
    index
}

struct Header {
    kind: ArchiveKind,
    stamp: ErfStamp,
    count: usize,
    /// Where the list of names starts.
    names: u32,
    /// Where an ERF lists the offsets and sizes. A RIM has them in the list of names.
    places: u32,
}

impl Header {
    /// The size of an ERF header. That of a RIM is smaller.
    const SIZE: u64 = 160;

    fn parse(head: &[u8]) -> Result<Self> {
        let mut reader = Reader::new("archive", head);
        let signature = reader.array()?;
        let Some(kind) = ArchiveKind::ALL.into_iter().find(|kind| *kind.signature() == signature) else {
            return Err(Reader::new("archive", head).error("this is neither an ERF nor a RIM file"));
        };
        let mut reader = Reader::new(kind.format(), head).at(4)?;
        let version = reader.clone();
        if reader.array()? != *b"V1.0" {
            return Err(version.error("unknown version"));
        }
        let header = if kind == ArchiveKind::Rim {
            let _reserved = reader.u32()?;
            let (count, names) = (reader.u32()? as usize, reader.u32()?);
            Self { kind, stamp: ErfStamp::default(), count, names, places: 0 }
        } else {
            let _descriptions: [u32; 2] = [reader.u32()?, reader.u32()?];
            let count = reader.u32()? as usize;
            let _descriptions = reader.u32()?;
            let (names, places) = (reader.u32()?, reader.u32()?);
            let stamp = ErfStamp { year: reader.u32()?, day: reader.u32()?, description: reader.u32()? };
            Self { kind, stamp, count, names, places }
        };
        if header.count > MAX_RESOURCES {
            return Err(
                reader.error(format!("lists {} resources; the games can address {MAX_RESOURCES}", header.count))
            );
        }
        Ok(header)
    }

    fn names_size(&self) -> u64 {
        self.count as u64 * if self.kind == ArchiveKind::Rim { 32 } else { 24 }
    }

    fn places_size(&self) -> u64 {
        if self.kind == ArchiveKind::Rim { 0 } else { self.count as u64 * 8 }
    }

    fn entries(&self, names: &[u8], places: &[u8], file_size: u64) -> Result<Vec<Entry>> {
        let mut names = Reader::part(self.kind.format(), names, self.names as usize);
        let places = Reader::part(self.kind.format(), places, self.places as usize);
        let mut entries = Vec::with_capacity(self.count);
        for _ in 0..self.count {
            let start = names.clone();
            let name = names.array::<16>()?;
            let name = StoredName::from_bytes(&name).ok_or_else(|| start.error("the resource name isn't ASCII"))?;
            let (kind, offset, size) = if self.kind == ArchiveKind::Rim {
                let (kind, _number) = (names.u32()? as u16, names.u32()?);
                (kind, names.u32()?, names.u32()?)
            } else {
                // The number says which place belongs to the name.
                let number = names.u32()? as usize % MAX_RESOURCES;
                let (kind, _unused) = (names.u16()?, names.u16()?);
                if number >= self.count {
                    return Err(start.error(format!("{name} is resource {number} of {}", self.count)));
                }
                let mut place = places.at(places.offset() + number * 8)?;
                (kind, place.u32()?, place.u32()?)
            };
            if u64::from(offset) + u64::from(size) > file_size {
                return Err(start.error(format!("{name} goes past the end of the file")));
            }
            entries.push(Entry { id: ResId::new(name.resref(), ResType(kind)), name, offset, size });
        }
        Ok(entries)
    }
}
