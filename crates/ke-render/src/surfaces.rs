//! What the surfaces of both games are made of. The games say only how they are coloured.
//!
//! [`SurfaceBook`] knows every texture that a model of the games shows. The lists in `content/surfaces/textures` were made by
//! looking at each of them, beside what the files say: how they are mixed and mirrored, on what kind of ground they lie, and
//! what models show them. People and agents refine them there. For a texture in no list there is a rule.

mod content;
mod rule;
mod survey;

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use ke_formats::Txi;
use ke_reflect::json::JsonError;

pub use content::{Glow, SurfaceDetail, SurfaceKind, SurfaceList, SurfaceLook, SurfaceLooks};
pub use survey::shown_textures;

use crate::rows::rows;

/// What every surface is made of, and how that looks.
#[derive(Clone, Debug)]
pub struct SurfaceBook {
    looks: SurfaceLooks,
    list: SurfaceList,
}

/// Why the files about surfaces can't be used.
#[derive(Debug)]
#[non_exhaustive]
pub enum SurfaceError {
    /// A file or folder can't be read.
    Read(PathBuf, io::Error),
    /// A file isn't what it should be.
    Content(PathBuf, JsonError),
    /// A texture is in two lists.
    Twice(String, PathBuf),
}

rows! {
    /// The look of one texture: `Look` in `scene.hlsli`.
    pub(crate) struct LookRow {
        roughness: f32,
        shiny_roughness: f32,
        metalness: f32,
        shiny_metalness: f32,
        mirrored: f32,
        glow: f32,
        glow_from: f32,
        /// The number of the kind, and flags above it.
        kind: u32,
    }
}

impl LookRow {
    /// Only coloured pixels glow.
    const GLOWS_IN_COLOR: u32 = 1 << 8;

    pub(crate) fn kind(&self) -> SurfaceKind {
        SurfaceKind::ALL[(self.kind & 0xff) as usize]
    }
}

impl SurfaceBook {
    /// Only the looks that come with the engine. The rule finds the kinds.
    pub fn shipped() -> Self {
        Self { looks: SurfaceLooks::shipped(), list: SurfaceList::default() }
    }

    /// Reads `looks.json` and the lists in `textures` from a folder.
    ///
    /// # Errors
    ///
    /// Fails when a file is missing or wrong, and says which and where.
    pub fn read(folder: &Path) -> Result<Self, SurfaceError> {
        let text = |path: &Path| fs::read_to_string(path).map_err(|error| SurfaceError::Read(path.into(), error));
        let path = folder.join("looks.json");
        let looks = SurfaceLooks::from_text(&text(&path)?).map_err(|error| SurfaceError::Content(path, error))?;
        let folder = folder.join("textures");
        let failed = |error| SurfaceError::Read(folder.clone(), error);
        let mut paths = Vec::new();
        for entry in fs::read_dir(&folder).map_err(failed)? {
            paths.push(entry.map_err(failed)?.path());
        }
        paths.retain(|path| path.extension().is_some_and(|extension| extension == "json"));
        paths.sort();
        let mut list = SurfaceList::default();
        for path in paths {
            let more = SurfaceList::from_text(&text(&path)?).map_err(|e| SurfaceError::Content(path.clone(), e))?;
            for (name, kind) in more.kinds {
                if list.kinds.insert(name.clone(), kind).is_some() {
                    return Err(SurfaceError::Twice(name, path));
                }
            }
            list.details.extend(more.details);
        }
        Ok(Self { looks, list })
    }

    /// The kinds of all listed textures.
    pub fn listed(&self) -> &BTreeMap<String, SurfaceKind> {
        &self.list.kinds
    }

    /// What a texture shows. The name has no capitals.
    pub fn kind_of(&self, name: &str, settings: &Txi) -> SurfaceKind {
        let listed = &self.list.kinds;
        listed.get(name).copied().unwrap_or_else(|| rule::guess(name, settings, listed))
    }

    /// How a texture looks.
    pub fn look_of(&self, name: &str, settings: &Txi) -> (SurfaceKind, SurfaceLook) {
        let kind = self.kind_of(name, settings);
        let look = self.looks.of(kind);
        (kind, self.list.details.get(name).map_or_else(|| look.clone(), |detail| look.with(detail)))
    }

    /// The same for the graphics card.
    pub(crate) fn row_of(&self, name: &str, settings: &Txi) -> LookRow {
        let (kind, look) = self.look_of(name, settings);
        let glow = look.glow.unwrap_or(Glow { strength: 0.0, from: 1.0, colored: false });
        let flags = if glow.colored { LookRow::GLOWS_IN_COLOR } else { 0 };
        LookRow {
            roughness: look.roughness,
            shiny_roughness: look.shiny_roughness,
            metalness: look.metalness,
            shiny_metalness: look.shiny_metalness,
            mirrored: look.mirrored,
            glow: glow.strength,
            glow_from: glow.from,
            kind: kind as u32 | flags,
        }
    }
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Content(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Twice(name, path) => write!(f, "{}: `{name}` is in another list, too", path.display()),
        }
    }
}

impl Error for SurfaceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read(_, error) => Some(error),
            Self::Content(_, error) => Some(error),
            Self::Twice(..) => None,
        }
    }
}
