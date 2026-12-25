use std::collections::BTreeMap;

use ke_audio::SoundInfo;
use ke_formats::{ReadError, ResRef, Resource, Resources, Stream};

/// How long the recorded lines of an install are, in milliseconds. They are the same for all modules.
///
/// The game goes by these numbers and never asks whether a sound is over, so it takes the same way on a computer without
/// speakers.
#[derive(Clone, Debug, Default)]
pub struct Lengths {
    pub(crate) voices: BTreeMap<ResRef, u32>,
}

impl Lengths {
    /// Finds all recordings of an install and measures them.
    ///
    /// # Errors
    ///
    /// Fails when a folder can't be listed. A single file that nobody can play counts as missing.
    pub fn read(resources: &Resources) -> Result<Self, ReadError> {
        let voices = resources.streams(Stream::Voice)?;
        let voices = voices.into_iter().filter_map(|(name, file)| Some((name, of_voice(&file)?)));
        Ok(Self { voices: voices.collect() })
    }
}

fn of_voice(file: &Resource) -> Option<u32> {
    if file.is_shipped()
        && let Some(millis) = by_size(file.size())
    {
        return Some(millis);
    }
    let info = file.read().map_err(|error| error.to_string());
    let info = info.and_then(|bytes| SoundInfo::read(&bytes).map_err(|error| error.to_string()));
    info.inspect_err(|error| ke_log::warn!("{}: {error}", file.place())).ok().map(|info| info.milliseconds())
}

/// The length of a recording in the form that all but four of the 31,000 of both games have: 58 bytes of a WAV file's header,
/// then MP3 frames of 48,000 bits a second.
fn by_size(size: u64) -> Option<u32> {
    const HEADER: u64 = 58;
    const FRAME: u64 = 216;
    const MILLIS_PER_FRAME: u64 = 36;
    let sound = size.checked_sub(HEADER)?;
    sound.is_multiple_of(FRAME).then(|| (sound / FRAME * MILLIS_PER_FRAME) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_a_usual_recording_tells_its_length() {
        assert_eq!(by_size(58 + 216 * 100), Some(3600));
        assert_eq!([by_size(57), by_size(58 + 216 * 100 + 1)], [None, None], "another form of file");
    }
}
