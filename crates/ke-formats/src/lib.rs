//! The games' file formats and the order in which resources are searched.
//!
//! Every byte this crate reads may come from a broken mod. A reader returns an error for a damaged or cut-off file; it
//! never panics, loops without end or allocates by a size it hasn't checked. The crate contains no `unsafe`.

#![forbid(unsafe_code)]

mod archive;
mod archive_writer;
mod base_game;
mod error;
mod folder;
pub mod gff;
mod install;
mod reader;
mod resource;
mod resources;
mod sha256;
mod storage;
mod stream;
mod text;
mod two_da;

pub use archive::{Archive, ArchiveKind, Entry, ErfStamp};
pub use archive_writer::{ArchiveWriter, RimLayout};
pub use error::{FormatError, ReadError, Result};
pub use install::Install;
pub use reader::Reader;
pub use resource::{Game, ResId, ResRef, ResType, StoredName};
pub use resources::{Resource, Resources, Screen, TextureQuality};
pub use sha256::Sha256;
pub use stream::Stream;
pub use text::{CodePage, Language};
pub use two_da::{Column, TwoDa};
