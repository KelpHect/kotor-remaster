use ke_formats::ResRef;
use ke_math::Vec3;

use crate::ObjectId;

/// Something the audio has to do after a step.
///
/// The game never hears back: it knows from the files how long a sound lasts.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundEvent {
    /// Start a sound.
    Play {
        /// The sound.
        sound: ResRef,
        /// Where it comes from.
        source: SoundSource,
        /// The volume, from 0 to 127.
        volume: u8,
        /// Whether it starts again at its end.
        looping: bool,
    },
    /// Stop every sound of an object.
    Stop {
        /// The object.
        object: ObjectId,
    },
}

/// Where a sound comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundSource {
    /// Nowhere in the world: heard the same everywhere.
    Everywhere,
    /// An object, which it follows.
    Object(ObjectId),
    /// A place in the world.
    Place(Vec3),
}
