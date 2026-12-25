use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ke_formats::{ResId, ResRef, ResType};
use ke_frame::MovieView;
use ke_jobs::{Background, Requests};
use ke_movie::{Info, Movie, MovieError, Picture, Player};

use crate::open_game::OpenGame;
use crate::pace::Pace;
use crate::speakers::Speakers;

/// Shows the movies that the program asks for, each until it is over or the player has seen enough.
#[derive(Debug)]
pub struct Theater {
    pace: Pace,
    workers: Background,
    now: Option<Showing>,
}

/// A movie, from the moment that the program asks for it.
#[derive(Debug)]
struct Showing {
    number: u32,
    opening: Requests<Result<Opened, MovieError>>,
    opened: Option<Opened>,
    /// The time in the movie.
    time: Duration,
}

#[derive(Debug)]
struct Opened {
    info: Info,
    /// Nobody looks at the pictures of a program that runs without a window, so it has no player.
    player: Option<Player>,
    sound: Option<Sound>,
}

/// The sound on its way to the speakers.
#[derive(Debug)]
struct Sound {
    way: ke_audio::MovieSound,
    /// Samples per second.
    rate: u32,
    /// How many samples went on their way.
    sent: usize,
    /// For how long nothing has been heard at the start.
    silence: Duration,
    /// Kept for its memory.
    buffer: Vec<[f32; 2]>,
}

/// How far picture and sound may be apart. Ears and eyes notice more than that.
const APART: Duration = Duration::from_millis(60);

/// How long the pictures wait for the first sound.
const LONGEST_SILENCE: Duration = Duration::from_millis(500);

impl Theater {
    pub fn new(pace: Pace, workers: Background) -> Self {
        Self { pace, workers, now: None }
    }

    /// Goes on for `seconds`. Says whether the movie is over.
    pub fn play(
        &mut self,
        movie: &MovieView,
        game: &Arc<OpenGame>,
        speakers: Option<&Speakers>,
        seconds: f32,
        skips: bool,
    ) -> bool {
        let showing = match &mut self.now {
            Some(showing) if showing.number == movie.number => showing,
            _ => {
                let mut opening = self.workers.requests();
                let (game, name, pace) = (game.clone(), movie.name.clone(), self.pace);
                opening.ask(move || Opened::new(&game, &name, pace));
                self.now.insert(Showing { number: movie.number, opening, opened: None, time: Duration::ZERO })
            }
        };
        if showing.opened.is_none()
            && let Some(opened) = self.pace.collect(&mut showing.opening)
        {
            match opened {
                Ok(mut opened) => {
                    opened.join(speakers);
                    showing.opened = Some(opened);
                }
                Err(error) => {
                    ke_log::warn!("the movie {}: {error}", movie.name);
                    return true;
                }
            }
        }
        let Some(opened) = &mut showing.opened else { return skips };
        showing.time = opened.go_on(showing.time + Duration::from_secs_f32(seconds));
        // The original goes on when it is the turn of the last picture (K1 0x00404c80).
        skips || showing.time >= opened.info.rate.start_of(opened.info.frames - 1)
    }

    /// Ends the movie.
    pub fn close(&mut self) {
        self.now = None;
    }

    /// The picture that is on now.
    pub fn picture(&mut self) -> Option<&Picture> {
        let showing = self.now.as_mut()?;
        let shown = showing.opened.as_mut()?.player.as_mut()?.picture(showing.time)?;
        Some(shown.picture)
    }
}

impl Opened {
    fn new(game: &OpenGame, name: &str, pace: Pace) -> Result<Self, MovieError> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "the game has no such movie");
        let id = ResRef::new(name).map(|name| ResId::new(name, ResType::BIK));
        let path: PathBuf = id.and_then(|id| game.install.find(id)).ok_or_else(missing)?.file();
        let movie = Movie::open(path)?;
        let info = movie.info().clone();
        let player = if pace == Pace::Live { Some(Player::new(movie)?) } else { None };
        Ok(Self { info, player, sound: None })
    }

    /// Leads the sound to the speakers.
    fn join(&mut self, speakers: Option<&Speakers>) {
        // The original plays the track with number 0.
        if let (Some(speakers), Some(track)) = (speakers, self.info.audio.iter().find(|track| track.id == 0)) {
            let way = speakers.audio.movie(track.rate);
            self.sound = Some(Sound { way, rate: track.rate, sent: 0, silence: Duration::ZERO, buffer: Vec::new() });
        }
    }

    /// Goes on to `time`, or to where the sound is, and gives the time it is then.
    fn go_on(&mut self, time: Duration) -> Duration {
        let (Some(player), Some(sound)) = (&mut self.player, &mut self.sound) else { return time };
        if let Some(error) = player.take_error() {
            ke_log::warn!("a movie ends early: {error}");
            return self.info.duration();
        }
        sound.buffer.resize(sound.way.room(), [0.0; 2]);
        let count = player.samples(&mut sound.buffer);
        if count > 0 {
            sound.way.write(&sound.buffer[..count]);
            sound.sent += count;
        }
        let heard = sound.way.played();
        if heard.is_zero() && sound.silence < LONGEST_SILENCE {
            // The pictures wait for the first sound.
            sound.silence += time;
            return Duration::ZERO;
        }
        let is_waiting = heard >= Duration::from_secs_f64(sound.sent as f64 / f64::from(sound.rate));
        // Without anything to hear, because the sound is late or over, the pictures go on alone.
        if is_waiting || time.abs_diff(heard) < APART { time } else { heard }
    }
}
