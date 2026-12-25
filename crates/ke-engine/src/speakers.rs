use std::io;

use ke_audio::{Audio, Setting};
use ke_frame::SoundSettings;
use ke_platform::{SoundOutput, SoundTarget};

use crate::open_game::OpenGame;
use crate::run_on_time;

/// The sound of the open game on its way to the player.
#[derive(Debug)]
pub struct Speakers {
    /// Goes first, because it takes the samples of the other.
    output: SoundOutput,
    pub audio: Audio,
}

impl Speakers {
    /// Starts to play. Without a sound device everything goes on in silence.
    pub fn start(game: &OpenGame, settings: &SoundSettings) -> io::Result<Self> {
        let files = game.assets.layers().game().clone();
        let (audio, mut mixer) = Audio::start(game.sounds.clone(), Box::new(files), run_on_time)?;
        audio.set(Setting::Player(settings.clone()));
        let output = SoundOutput::start(SoundTarget::Default, move |frames| mixer.mix(frames))?;
        Ok(Self { output, audio })
    }

    /// Puts into the log why there is no sound, when that has changed.
    pub fn report(&self) {
        if let Some(problem) = self.output.take_problem() {
            ke_log::warn!("no sound: {problem}");
        }
    }
}
