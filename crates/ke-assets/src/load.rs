use std::fmt;

use ke_formats::ResType;
use ke_jobs::quietly;

use crate::asset::{AnyAsset, AssetKind, Converter, Entry, FileContent, Needs};
use crate::assets::Origin;
use crate::layers::{Found, Layers};
use crate::store::{ContentHash, Key, Store};

/// An asset, ready to be used.
pub(crate) struct Loaded {
    pub(crate) key: Key,
    pub(crate) value: AnyAsset,
    pub(crate) needs: Needs,
    /// How large it is in the store without its data.
    pub(crate) info_bytes: usize,
    pub(crate) data: Vec<u8>,
    pub(crate) origin: Origin,
    /// Whether it was converted just now.
    pub(crate) is_new: bool,
}

/// Why there is no asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// None of the layers has it.
    Missing(String),
    /// Its files can't be read or converted.
    Broken(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(files) => write!(f, "there is no {files}"),
            Self::Broken(problem) => f.write_str(problem),
        }
    }
}

/// Takes an asset from the store, or converts it and puts it there. `None` when it is still the one with the key `known`.
pub(crate) fn load(
    layers: &Layers,
    kind: AssetKind,
    name: &str,
    known: Option<Key>,
    store: Option<&Store>,
) -> Result<Option<Loaded>, Fault> {
    let converter = Converter::for_kind(kind);
    let sources = Sources::find(layers, kind, name, store)?;
    let key = sources.key(kind);
    if known == Some(key) {
        return Ok(None);
    }
    // What the program has made is soon out of date.
    let store = store.filter(|_| sources.files.iter().all(Found::is_file));
    let _claim = store.and_then(|store| store.claim_soon(key));
    let mut places: Vec<String> = sources.files.iter().map(|file| file.place().into_owned()).collect();
    places.dedup();
    let origin = Origin { layer: sources.files[0].layer(), places };
    let ready = |entry: Entry, (value, needs), is_new| {
        Some(Loaded { key, value, needs, info_bytes: entry.info.len(), data: entry.data, origin, is_new })
    };
    if let Some(store) = store
        && let Some(entry) = store.read(key)
    {
        match (converter.read)(name, &entry.info) {
            Ok(asset) => return Ok(ready(entry, asset, false)),
            Err(error) => {
                ke_log::warn!("the converted {kind} {name} is made again: {error}");
                store.forget(key);
            }
        }
    }
    let entry = sources.make(converter)?;
    if let Some(store) = store {
        store.write(key, kind, name, &entry);
    }
    // What is shown always comes out of the stored form, so it is the same whether it was converted just now or not.
    let asset = (converter.read)(name, &entry.info).map_err(|error| Fault::Broken(error.to_string()))?;
    Ok(ready(entry, asset, true))
}

/// Puts an asset into the store when it isn't there yet. Says whether it was converted, and what it needs when the caller
/// `wants_needs`.
pub(crate) fn prepare(
    layers: &Layers,
    kind: AssetKind,
    name: &str,
    store: &Store,
    wants_needs: bool,
) -> Result<(bool, Needs), Fault> {
    let converter = Converter::for_kind(kind);
    let needs = |info: &[u8]| (converter.read)(name, info).map(|(_, needs)| needs).unwrap_or_default();
    let sources = Sources::find(layers, kind, name, Some(store))?;
    let key = sources.key(kind);
    let _claim = store.claim(key);
    if store.has(key) {
        let info = if wants_needs { store.read_info(key) } else { None };
        return Ok((false, info.map(|info| needs(&info)).unwrap_or_default()));
    }
    let entry = quietly(|| sources.make(converter))?;
    store.write(key, kind, name, &entry);
    Ok((true, if wants_needs { needs(&entry.info) } else { Needs::new() }))
}

/// The files an asset is made of. They are only read when their hashes aren't known yet, or when it has to be converted.
struct Sources {
    files: Vec<Found>,
    hashes: Vec<(ResType, ContentHash)>,
    contents: Vec<Option<Vec<u8>>>,
}

impl Sources {
    fn find(layers: &Layers, kind: AssetKind, name: &str, store: Option<&Store>) -> Result<Self, Fault> {
        let files = (Converter::for_kind(kind).files)(layers, name).map_err(Fault::Missing)?;
        let mut this = Self { hashes: Vec::new(), contents: Vec::new(), files };
        for file in &this.files {
            let (path, kind) = (file.path(), file.kind());
            let store = store.filter(|_| file.is_file());
            let known = store.and_then(|store| store.known_hash(&path, name, kind));
            let (hash, content) = match (known, store) {
                (Some(hash), _) => (hash, None),
                (None, Some(store)) => {
                    let (hash, content) = store.hash_while_reading(&path, (name, kind), || read(file))?;
                    (hash, Some(content))
                }
                (None, None) => {
                    let content = read(file)?;
                    (ContentHash::of(&content), Some(content))
                }
            };
            this.hashes.push((kind, hash));
            this.contents.push(content);
        }
        Ok(this)
    }

    fn key(&self, kind: AssetKind) -> Key {
        Key::new(kind, &self.hashes)
    }

    /// Reads the files that weren't read yet and converts them.
    fn make(self, converter: &Converter) -> Result<Entry, Fault> {
        let place = self.files[0].place().into_owned();
        let contents = self
            .files
            .iter()
            .zip(self.contents)
            .map(|(file, content)| Ok((file.kind(), content.map_or_else(|| read(file), Ok)?)));
        let contents = contents.collect::<Result<Vec<FileContent>, Fault>>()?;
        (converter.convert)(&contents).map_err(|error| Fault::Broken(format!("{place}: {error}")))
    }
}

fn read(file: &Found) -> Result<Vec<u8>, Fault> {
    file.read().map_err(|error| Fault::Broken(error.to_string()))
}
