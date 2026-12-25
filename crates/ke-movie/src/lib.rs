//! The games' movies: Bink 1 files (`.bik`), read, decoded and played.
//!
//! [`Player`] decodes a movie in the background and hands out the picture and the sound for a time. [`Movie`] reads a file
//! frame by frame. Its [`Info`] has size, length and sound tracks, and costs no decoding: the game takes the length of a
//! movie from there.
//!
//! The crate reads what the movies of both games use, which is revision `i` without transparency and with sound in cosine
//! transform. Other files are refused with an error. A damaged or cut-off file gives an error too; it never causes a panic,
//! an endless loop or an allocation by a size that wasn't checked.
//!
//! What the format means comes from the published descriptions (MultimediaWiki: Bink Container, Bink Video, Bink Audio)
//! and, where they stop, from the original's own decoder, `binkw32.dll` 1.5v of K1. Addresses without the name of a game are
//! places in that file. K2 has version 1.6b with the same tables.

#![forbid(unsafe_code)]

mod audio;
mod bits;
mod block;
mod bundle;
mod container;
mod cosine;
mod error;
mod picture;
mod player;
mod tables;
#[cfg(any(test, feature = "test-util"))]
#[cfg_attr(not(test), allow(dead_code, reason = "other crates only need whole files"))]
pub mod testing;
mod transform;
mod tree;
mod video;

pub use audio::AudioDecoder;
pub use container::{AudioPacket, AudioTrack, Frame, FrameRate, Info, Movie};
pub use error::{MovieError, Result};
pub use picture::{Picture, Plane};
pub use player::{Player, Shown};
pub use video::VideoDecoder;
