//! Sound of both games: decoding, streaming, mixing, placement in space and reverberation.
//!
//! The mixer runs on the sound device's thread, where it takes no lock, allocates nothing and reads no file.

#![forbid(unsafe_code)]

mod adpcm;
mod decoder;
mod file;
mod mp3;

pub use decoder::Decoder;
pub use file::{Channels, SoundInfo};
