//! Sound of both games: decoding, streaming, mixing, placement in space and reverberation.
//!
//! The mixer runs on the sound device's thread, where it takes no lock, allocates nothing and reads no file.

#![forbid(unsafe_code)]

mod adpcm;
mod decoder;
mod director;
#[cfg(test)]
mod director_tests;
mod echo;
mod emitters;
mod file;
mod groups;
mod library;
mod mixer;
mod mp3;
mod place;
mod playing;
mod random;
mod ring;
mod score;
mod sound;
mod stage;
mod tables;

pub use decoder::Decoder;
pub use echo::Echoes;
pub use file::{Channels, SoundInfo};
pub use library::{Library, SoundFile, Walls};
pub use mixer::{Mixer, RATE};
pub use sound::{MovieSound, Setting, Sound, Studio};
pub use tables::Tables;

#[cfg(test)]
#[global_allocator]
static ALLOCATOR: ke_platform::testing::WatchedAllocator = ke_platform::testing::WatchedAllocator;
