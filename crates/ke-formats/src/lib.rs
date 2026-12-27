//! The games' file formats and the order in which resources are searched.
//!
//! Every byte this crate reads may come from a broken mod. A reader returns an error for a damaged or cut-off file; it
//! never panics, loops without end or allocates by a size it hasn't checked. The crate contains no `unsafe`.

#![forbid(unsafe_code)]

mod archive;
mod archive_writer;
pub mod area;
mod base_game;
mod checkup;
#[cfg(test)]
mod damage;
pub mod dlg;
mod error;
mod fac;
mod folder;
pub mod gff;
pub mod gltf;
pub mod gui;
pub mod ifo;
mod inflate;
mod install;
mod jrl;
mod lip;
mod ltr;
mod lyt;
#[cfg(feature = "test-util")]
pub mod made_up;
pub mod model;
mod mods;
pub mod objects;
pub mod png;
mod pth;
mod reader;
mod resource;
mod resources;
pub mod save;
mod scan;
mod sha256;
mod ssf;
pub mod state;
mod storage;
mod stream;
mod talk_table;
mod text;
pub mod texture;
mod two_da;
mod txi;
pub mod variables;
mod view;
#[cfg(test)]
mod view_tests;
mod vis;
mod walkmesh;

pub use archive::{Archive, ArchiveKind, Entry, ErfStamp};
pub use archive_writer::{ArchiveWriter, RimLayout};
pub use checkup::{Checkup, Finding};
pub use error::{FormatError, ReadError, Result};
pub use fac::{Fac, Faction, Reputation};
pub use install::Install;
pub use jrl::{Jrl, Quest, QuestState};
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
pub use view::Rgb;
pub use vis::Vis;
pub use walkmesh::{WalkBorder, WalkBox, WalkBoxContent, WalkEdge, WalkFace, Walkmesh};
