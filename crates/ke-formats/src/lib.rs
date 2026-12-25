//! The games' file formats and the order in which resources are searched.
//!
//! Every byte this crate reads may come from a broken mod. A reader returns an error for a damaged or cut-off file; it
//! never panics, loops without end or allocates by a size it hasn't checked. The crate contains no `unsafe`.

#![forbid(unsafe_code)]

mod archive;
mod archive_writer;
mod base_game;
mod checkup;
#[cfg(test)]
mod damage;
mod error;
mod folder;
pub mod gff;
mod install;
mod lip;
mod ltr;
mod lyt;
pub mod model;
mod mods;
mod pth;
mod reader;
mod resource;
mod resources;
mod scan;
mod sha256;
mod ssf;
mod storage;
mod stream;
mod talk_table;
mod text;
pub mod texture;
mod two_da;
mod txi;
mod vis;
mod walkmesh;

pub use archive::{Archive, ArchiveKind, Entry, ErfStamp};
pub use archive_writer::{ArchiveWriter, RimLayout};
pub use checkup::{Checkup, Finding};
pub use error::{FormatError, ReadError, Result};
pub use install::Install;
pub use lip::{Lip, LipKey};
pub use ltr::Ltr;
pub use lyt::{Lyt, LytModel};
pub use mods::{Mod, ModOverlap, ModProblem, ModVersion, Mods};
pub use pth::{PathPoint, Pth};
pub use reader::Reader;
pub use resource::{Game, ResId, ResRef, ResType, StoredName};
pub use resources::{Resource, Resources, Screen, TextureQuality};
pub use sha256::Sha256;
pub use ssf::Ssf;
pub use stream::Stream;
pub use talk_table::{Line, TalkTable};
pub use text::{CodePage, Language};
pub use two_da::{Column, TwoDa};
pub use txi::{Blending, Font, Procedure, ProcedureKind, Txi};
pub use vis::Vis;
pub use walkmesh::{WalkBorder, WalkBox, WalkBoxContent, WalkEdge, WalkFace, Walkmesh};
