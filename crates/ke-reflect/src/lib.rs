//! One description of every type of game state, content and settings, derived from its Rust definition.
//!
//! Saves, replays, state comparison, the console, the inspector, the editor and the validation of files all use it.
//!
//! ```
//! use ke_reflect::{Decoder, Encoder, Reflect};
//!
//! /// A light in a room.
//! #[derive(Debug, PartialEq, Reflect)]
//! struct Light {
//!     /// How strong it is.
//!     #[reflect(unit = "lm", range = 0.0..=100_000.0, default = 800.0)]
//!     intensity: f32,
//!     /// The rooms it reaches.
//!     rooms: Vec<String>,
//!     #[reflect(rebuilt)]
//!     on_screen: bool,
//! }
//!
//! let light = Light { intensity: 1200.0, rooms: vec!["m01aa_01a".to_owned()], on_screen: true };
//! let mut out = Encoder::new();
//! light.encode(&mut out);
//! let read = Light::decode(&mut Decoder::new(out.as_bytes()))?;
//! assert_eq!(read, Light { on_screen: false, ..light });
//! # Ok::<(), ke_reflect::DecodeError>(())
//! ```

#![forbid(unsafe_code)]

mod basic;
mod decode;
mod describe;
mod encode;
mod hash;
mod reflect;

pub use decode::{DecodeError, Decoder};
pub use describe::{Describe, Field, Fields, Kind, Limits, Type, Variant};
pub use encode::Encoder;
pub use hash::hash;
pub use ke_reflect_derive::Reflect;
pub use reflect::Reflect;
