use ke_formats::{ReadError, ResId, ResRef, ResType, Resources, Stream};
use ke_math::Vec3;

/// The file of a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundFile {
    /// Its name.
    pub name: ResRef,
    /// The kind of folder a streamed sound lies in. The others are resources.
    pub stream: Option<Stream>,
}

/// Where the sounds are read from.
pub trait Library {
    /// The bytes of a file, or nothing if it doesn't exist.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read.
    fn sound(&self, file: SoundFile) -> Result<Option<Vec<u8>>, ReadError>;
}

impl Library for Resources {
    fn sound(&self, SoundFile { name, stream }: SoundFile) -> Result<Option<Vec<u8>>, ReadError> {
        let found = match stream {
            Some(stream) => self.find_stream(stream, name),
            None => self.find(ResId::new(name, ResType::WAV)),
        };
        found.map(|resource| resource.read()).transpose()
    }
}

/// The bytes of a file. What is wrong with it is said in the log.
pub(crate) fn read(library: &dyn Library, file: SoundFile) -> Option<Vec<u8>> {
    match library.sound(file) {
        Ok(bytes) => {
            if bytes.is_none() {
                ke_log::debug!("there is no sound {}", file.name);
            }
            bytes
        }
        Err(error) => {
            ke_log::warn!("{error}");
            None
        }
    }
}

/// What stands between the listener and a sound.
pub trait Walls {
    /// How much of a sound is kept away on this way, from 0 to 1.
    fn between(&self, from: Vec3, to: Vec3) -> f32;
}
