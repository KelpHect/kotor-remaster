//! Sound of both games: decoding, streaming, mixing, placement in space and reverberation.
//!
//! [`Audio`] decides on a thread of its own what is heard. The [`Mixer`] runs on the thread of the sound device, where it
//! takes no lock, allocates nothing and reads no file. The game waits for neither of them.
//!
//! ```no_run
//! use ke_audio::{Audio, Setting, Tables};
//! use ke_formats::Install;
//! use ke_frame::{Listener, SoundEvent};
//! use ke_math::Vec3;
//! use ke_platform::{SoundOutput, SoundTarget};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let install = Install::open("C:/Games/swkotor")?;
//! let tables = Tables::read(install.resources(), install.game(), &install.talk_table()?)?;
//! let (audio, mut mixer) = Audio::start(tables, Box::new(install.resources().clone()), || ())?;
//! let output = SoundOutput::start(SoundTarget::Default, move |frames| mixer.mix(frames))?;
//!
//! // For each step of the game, with everything that it asked for.
//! audio.step(1, vec![SoundEvent::Interface(0)]);
//! // For each picture.
//! audio.set(Setting::Listener(Listener { place: Vec3::ZERO, forward: Vec3::Y, up: Vec3::Z }));
//! // After another module was mounted.
//! audio.set(Setting::Library(Box::new(install.resources().clone())));
//! # drop(output);
//! # Ok(())
//! # }
//! ```
//!
//! Tests and recordings use a [`Studio`] instead, which has no threads and gives the same samples each time.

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
