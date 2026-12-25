//! What the screens have to know of a picture before it is loaded: how large it is and how it is used.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::{fs, io};

use ke_formats::texture::Texture;
use ke_formats::{Blending, Font, ResId, ResRef, ResType, Resource, Resources, Txi};
use ke_reflect::{Reflect, binary, hash};

use crate::kept::write;

/// The pictures that the screens can show, by their names.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Catalogue {
    /// Another number when one of the files has changed.
    state: u64,
    pictures: BTreeMap<ResRef, PictureInfo>,
}

#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct PictureInfo {
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// It is added to what is behind it.
    pub is_added: bool,
    /// It is smooth between its pixels.
    pub is_smooth: bool,
    /// Where its letters are, when it is a font.
    pub font: Option<Font>,
}

/// The pack with the pictures of the interface.
const PACK: &str = "swpc_tex_gui.erf";

impl Catalogue {
    /// Takes the catalogue that an earlier run has written, or looks at all pictures when something has changed since. These are
    /// the pictures of the pack for the interface, and those that layouts name.
    pub fn load(resources: &Resources, named: &BTreeSet<ResRef>, path: &Path) -> Self {
        let start = Instant::now();
        let is_in_pack = |name: &ResRef| {
            resources.find_all(ResId::new(*name, ResType::TPC)).any(|resource| resource.place().ends_with(PACK))
        };
        let packed = resources.names(ResType::TPC).into_iter().filter(is_in_pack);
        let names: BTreeSet<ResRef> = packed.chain(named.iter().copied()).collect();
        let files: Vec<(ResRef, Resource)> =
            names.into_iter().filter_map(|name| Some((name, resources.find_texture(name)?))).collect();
        let state = state(&files);
        if let Some(known) = read(path).filter(|known| known.state == state) {
            return known;
        }
        let pictures = files.iter().filter_map(|(name, file)| match PictureInfo::read(resources, file) {
            Ok(info) => Some((*name, info)),
            Err(problem) => {
                ke_log::warn!("the picture {name}: {problem}");
                None
            }
        });
        let this = Self { state, pictures: pictures.collect() };
        ke_log::info!("looked at {} pictures of the interface in {:.2} s", files.len(), start.elapsed().as_secs_f32());
        if let Err(error) = write(path, binary::to_document(&this)) {
            ke_log::warn!("{}: {error}", path.display());
        }
        this
    }

    pub fn find(&self, name: ResRef) -> Option<&PictureInfo> {
        self.pictures.get(&name)
    }
}

impl PictureInfo {
    /// Looks at the file of a picture.
    pub fn read(resources: &Resources, file: &Resource) -> Result<Self, String> {
        let bytes = file.read().map_err(|error| error.to_string())?;
        let texture = Texture::read(file.id().kind, &bytes).map_err(|error| error.to_string())?;
        let beside = || Some(Txi::read(&resources.read(ResId::new(file.id().name, ResType::TXI)).ok()?));
        let settings = texture.settings.or_else(beside).unwrap_or_default();
        Ok(Self {
            size: [texture.width, texture.height],
            is_added: settings.blending == Blending::Additive,
            is_smooth: settings.filter,
            font: settings.font,
        })
    }
}

/// A number for the files as they are now: which they are, how large, and when they were written.
fn state(files: &[(ResRef, Resource)]) -> u64 {
    let mut times: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let mut time_of = |path: PathBuf| {
        *times.entry(path).or_insert_with_key(|path| {
            let written = fs::metadata(path).and_then(|data| data.modified()).ok();
            written
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |time| time.as_nanos() as u64)
        })
    };
    let facts: Vec<(ResRef, String, u64, u64)> = files
        .iter()
        .map(|(name, file)| (*name, file.place().into_owned(), file.size(), time_of(file.file())))
        .collect();
    hash(&facts)
}

fn read(path: &Path) -> Option<Catalogue> {
    match fs::read(path) {
        // One that an older or newer program wrote is made again.
        Ok(bytes) => binary::from_document(&bytes).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            ke_log::warn!("{}: {error}", path.display());
            None
        }
    }
}
