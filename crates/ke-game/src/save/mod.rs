//! Saved games: ours, and those of the original.
//!
//! Ours is the whole world with a [`Header`] for the list, in a file that [`Saves`] keeps. What it goes on with is exactly
//! what was there.
//!
//! A save of the original is a folder. Its largest file is an archive with the companions, the inventory, what the factions
//! think, and an archive for every module where the party has been. Those are read all at once, so that a world from a save
//! is like any other: it knows the modules that the party has left, and they need nothing of the save any more.
//!
//! [`Export`] writes a world as such a save again. `action.rs`, `state.rs` and `numbers.rs` have both directions side by side.
//! `modules.rs`, `party.rs` and `original.rs` read, and `write/` writes.
//!
//! What a save can't say is as in the original after loading: a creature starts its rhythm anew, nobody remembers the last
//! events, and the module runs its scripts for the party's arrival once more (K1 0x004b5c50).

mod action;
mod folder;
mod header;
mod modules;
mod numbers;
mod original;
mod party;
mod state;
mod write;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

use ke_formats::gff::{Gff, Struct};
use ke_formats::{FormatError, ReadError};
use ke_math::Vec3;
use ke_reflect::binary::DocumentError;

use crate::module::OpenError;

pub use folder::{Save, SaveError, Saves, Slot};
pub use header::Header;
pub(crate) use numbers::Numbers;
pub use original::OriginalSave;
pub use write::Export;

/// Why a saved game can't be loaded.
#[derive(Debug)]
pub enum LoadError {
    /// A file is missing or damaged.
    File(ReadError),
    /// The files are whole, but there is no game without this.
    Lacks(&'static str),
    /// The world in it can't be read.
    World(DocumentError),
    /// The module can't be opened.
    Module(OpenError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => error.fmt(f),
            Self::Lacks(what) => write!(f, "the save has no {what}"),
            Self::World(error) => error.fmt(f),
            Self::Module(error) => error.fmt(f),
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Lacks(_) => None,
            Self::World(error) => Some(error),
            Self::Module(error) => Some(error),
        }
    }
}

impl From<ReadError> for LoadError {
    fn from(error: ReadError) -> Self {
        Self::File(error)
    }
}

impl From<OpenError> for LoadError {
    fn from(error: OpenError) -> Self {
        Self::Module(error)
    }
}

/// Reads a GFF file. `path` is only for the message when it is damaged.
fn parse(path: PathBuf, file: &[u8]) -> Result<Struct, ReadError> {
    let damaged = |cause: FormatError| ReadError::Format { path, cause };
    Gff::read(file).map(|file| file.root).map_err(damaged)
}

fn vector(from: &Struct, labels: [&str; 3]) -> Vec3 {
    Vec3::from(labels.map(|label| from.f32(label).unwrap_or_default()))
}
