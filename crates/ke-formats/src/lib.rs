//! The games' file formats and the order in which resources are searched.
//!
//! Every byte this crate reads may come from a broken mod. A reader returns an error for a damaged or cut-off file; it
//! never panics, loops without end or allocates by a size it hasn't checked. The crate contains no `unsafe`.

#![forbid(unsafe_code)]

mod error;
mod reader;
mod resource;

pub use error::{FormatError, Result};
pub use reader::Reader;
pub use resource::{Game, ResId, ResRef, ResType};
