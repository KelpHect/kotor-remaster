use std::collections::HashMap;
use std::path::Path;

use crate::archive::{MAX_RESOURCES, first_of_each};
use crate::storage::Storage;
use crate::{FormatError, ReadError, Reader, ResId, ResType, Result};

/// The resources of the base game: `chitin.key` lists them, the BIF files in `data` hold them.
#[derive(Debug)]
pub(crate) struct BaseGame {
    bifs: Vec<Bif>,
    pub(crate) entries: Vec<BaseEntry>,
    index: HashMap<ResId, u32>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BaseEntry {
    pub(crate) id: ResId,
    pub(crate) size: u32,
    offset: u32,
    bif: u16,
}

#[derive(Debug)]
struct Bif {
    /// Path in the install, such as `data/2da.bif`.
    name: String,
    storage: Storage,
}

impl BaseGame {
    /// Opens the key file in the folder `root` and every BIF it names.
    pub(crate) fn open(root: &Path) -> Result<Self, ReadError> {
        let key = Key::open(root)?;
        let mut bifs = Vec::with_capacity(key.bifs.len());
        let mut places = Vec::with_capacity(key.bifs.len());
        for KeyBif { name, .. } in key.bifs {
            let storage = Storage::open(&root.join(&name))?;
            places.push(bif_places(&storage)?);
            bifs.push(Bif { name, storage });
        }
        let mut entries = Vec::with_capacity(key.entries.len());
        for KeyEntry { id, number } in key.entries {
            // Twelve bits for the BIF, and of the rest the games use the low 14 as position (K1 0x0040da20).
            let (bif, position) = ((number >> 20) as usize, number as usize % MAX_RESOURCES);
            let place = places.get(bif).and_then(|places| places.get(position));
            let Some(&(offset, size)) = place else {
                let problem = format!("{id} is resource {position} of BIF {bif}, which doesn't exist").into();
                let cause = FormatError { format: "KEY", offset: 0, problem };
                return Err(ReadError::Format { path: root.join("chitin.key"), cause });
            };
            entries.push(BaseEntry { id, size, offset, bif: bif as u16 });
        }
        let index = first_of_each(entries.iter().map(|entry| entry.id));
        Ok(Self { bifs, entries, index })
    }

    pub(crate) fn position(&self, id: ResId) -> Option<u32> {
        self.index.get(&id).copied()
    }

    /// The BIF that holds a resource.
    pub(crate) fn bif_name(&self, entry: &BaseEntry) -> &str {
        &self.bifs[usize::from(entry.bif)].name
    }

    pub(crate) fn read(&self, entry: &BaseEntry) -> Result<Vec<u8>, ReadError> {
        self.bifs[usize::from(entry.bif)].storage.read(entry.offset, entry.size.into())
    }
}

/// The contents of `chitin.key`.
pub(crate) struct Key {
    pub(crate) bifs: Vec<KeyBif>,
    entries: Vec<KeyEntry>,
}

pub(crate) struct KeyBif {
    /// Its path in the install with `/` between folder and file.
    pub(crate) name: String,
    /// The size it should have.
    pub(crate) size: u32,
}

struct KeyEntry {
    id: ResId,
    /// Says in which BIF the resource lies and where.
    number: u32,
}

impl Key {
    pub(crate) fn open(root: &Path) -> Result<Self, ReadError> {
        let file = Storage::open(&root.join("chitin.key"))?;
        Self::parse(&file.read(0, file.length())?).map_err(|error| file.damaged(error))
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        let file = Reader::new("KEY", bytes);
        let mut head = file.clone();
        if head.array()? != *b"KEY V1  " {
            return Err(file.error("this is not a KEY file of version 1"));
        }
        let (bif_count, entry_count) = (head.u32()? as usize, head.u32()? as usize);
        let (bif_list, entry_list) = (head.u32()? as usize, head.u32()? as usize);

        let mut list = file.at(bif_list)?;
        let mut bifs = Vec::new();
        for _ in 0..bif_count {
            let start = list.clone();
            let size = list.u32()?;
            let (name, length, _drives) = (list.u32()? as usize, list.u16()?, list.u16()?);
            let name = file.at(name)?.bytes(length.into())?;
            let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
            let name = std::str::from_utf8(name).ok().filter(|name| name.is_ascii() && !name.is_empty());
            let name = name.ok_or_else(|| start.error("the name of a BIF file isn't ASCII"))?.replace('\\', "/");
            bifs.push(KeyBif { name, size });
        }

        let mut list = file.at(entry_list)?;
        let mut entries = Vec::with_capacity(entry_count.min(list.remaining() / 22));
        for _ in 0..entry_count {
            let (name, kind) = (list.resref()?, ResType(list.u16()?));
            entries.push(KeyEntry { id: ResId::new(name, kind), number: list.u32()? & 0x3fff_ffff });
        }
        Ok(Self { bifs, entries })
    }
}

/// Offset and size of every resource in a BIF file.
pub(crate) fn bif_places(bif: &Storage) -> Result<Vec<(u32, u32)>, ReadError> {
    let parse_head = |bytes: &[u8]| -> Result<(u32, u32)> {
        let mut head = Reader::new("BIF", bytes);
        if head.array()? != *b"BIFFV1  " {
            return Err(Reader::new("BIF", bytes).error("this is not a BIF file of version 1"));
        }
        // The games read only the first of two kinds of resources, and the files have no others.
        let (count, _fixed, list) = (head.u32()?, head.u32()?, head.u32()?);
        if u64::from(list) + u64::from(count) * 16 > bif.length() {
            return Err(head.error(format!("the list of {count} resources goes past the end of the file")));
        }
        Ok((count, list))
    };
    let parse_list = |bytes: &[u8], (count, start): (u32, u32)| -> Result<Vec<(u32, u32)>> {
        let mut list = Reader::part("BIF", bytes, start as usize);
        let mut places = Vec::with_capacity(count as usize);
        for number in 0..count {
            let start = list.clone();
            let (_number, offset, size, _kind) = (list.u32()?, list.u32()?, list.u32()?, list.u32()?);
            if u64::from(offset) + u64::from(size) > bif.length() {
                return Err(start.error(format!("resource {number} goes past the end of the file")));
            }
            places.push((offset, size));
        }
        Ok(places)
    };
    let head = parse_head(&bif.read(0, 20)?).map_err(|error| bif.damaged(error))?;
    parse_list(&bif.read(head.1, u64::from(head.0) * 16)?, head).map_err(|error| bif.damaged(error))
}
