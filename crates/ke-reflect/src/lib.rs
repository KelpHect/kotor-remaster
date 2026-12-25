//! One description of every type of game state, content and settings, derived from its Rust definition.
//!
//! [`Reflect`](derive@Reflect) on a type is all it takes. The description then gives:
//!
//! | For | Use |
//! |---|---|
//! | saves and replays | [`binary::to_document`], [`binary::from_document`] |
//! | files of people and agents | [`json::to_document`], [`json::from_document`], [`json::document_schema`] |
//! | the check of a replay | [`hash()`], and [`compare()`] to see what went another way |
//! | the console, the inspector and the editor | [`read_part`], [`write_part`], [`remove_part`] |
//! | undo | the [`Change`] that these and [`compare()`] give |
//! | commands for tools | [`macro@commands`], [`Commands`] |
//! | answers of tools | [`json::to_line`], [`json::schema`] |
//!
//! ```
//! use ke_reflect::{Reflect, json};
//!
//! /// A light in a room.
//! #[derive(Debug, PartialEq, Reflect)]
//! struct Light {
//!     /// How strong it is.
//!     #[reflect(unit = "lm", range = 0.0..=100_000.0)]
//!     intensity: f32,
//!     /// The rooms it reaches.
//!     #[reflect(default)]
//!     rooms: Vec<String>,
//!     #[reflect(rebuilt)]
//!     on_screen: bool,
//! }
//!
//! let light = Light { intensity: 1200.0, rooms: Vec::new(), on_screen: false };
//! assert_eq!(json::from_text(r#"{"intensity": 1200}"#), Ok(light));
//!
//! let error = json::from_text::<Light>(r#"{"intensity": -1}"#).unwrap_err();
//! assert_eq!(error.to_string(), "line 1: intensity: -1 isn't allowed; allowed are 0 to 100000 lm");
//! ```
//!
//! A type that has changed counts its version up and says how to read the older ones. Here version 2 went from watts to
//! lumens, and version 3 added the temperature:
//!
//! ```
//! use ke_reflect::Reflect;
//!
//! #[derive(Reflect)]
//! #[reflect(version = 3, from = LampV1)]
//! struct Lamp {
//!     lumens: f32,
//!     #[reflect(since = 3, default = 4000.0, unit = "K")]
//!     temperature: f32,
//! }
//!
//! #[derive(Reflect)]
//! #[reflect(name = "Lamp")]
//! struct LampV1 {
//!     watts: f32,
//! }
//!
//! impl From<LampV1> for Lamp {
//!     fn from(old: LampV1) -> Self {
//!         Self { lumens: old.watts * 100.0, temperature: 4000.0 }
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

mod basic;
pub mod binary;
mod change;
mod command;
mod compare;
mod compress;
mod decode;
mod describe;
mod encode;
mod hash;
pub mod json;
mod path;
mod reflect;
mod versions;
mod walk;

pub use change::{Change, PartError, Value, read_part, remove_part, write_part};
pub use command::{Call, Command, CommandError, Commands, Deadline, page};
pub use compare::compare;
pub use decode::{DecodeError, Decoder};
pub use describe::{Describe, Field, Fields, Kind, Limits, Type, Variant};
pub use encode::Encoder;
pub use hash::{hash, hash_bytes};
pub use ke_reflect_derive::{Reflect, commands};
pub use reflect::{Edit, Reflect};
pub use versions::layout_hash;
