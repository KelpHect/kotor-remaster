//! Sound of both games: decoding, streaming, mixing, placement in space and reverberation.
//!
//! The mixer runs on the sound device's thread, where it takes no lock, allocates nothing and reads no file.

#![forbid(unsafe_code)]

mod adpcm;
mod audio;
mod decoder;
mod director;
#[cfg(test)]
mod director_tests;
mod echo;
mod emitters;
mod file;
mod groups;
mod head;
mod library;
mod mixer;
mod mp3;
mod place;
mod playing;
mod random;
mod ring;
mod score;
mod stage;
mod tables;
mod walls;

pub use audio::{Audio, MovieSound, Setting, Studio};
pub use decoder::Decoder;
pub use echo::Echoes;
pub use file::{Channels, SoundInfo};
pub use library::{Library, SoundFile};
pub use mixer::{Mixer, RATE};
pub use playing::Hearing;
pub use tables::Tables;
pub use walls::{Barrier, Hit, Walls};

#[cfg(test)]
#[global_allocator]
static ALLOCATOR: ke_platform::testing::WatchedAllocator = ke_platform::testing::WatchedAllocator;
