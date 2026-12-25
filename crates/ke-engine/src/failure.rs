use std::error::Error;
use std::fmt;

use ke_formats::{Game, ReadError};
use ke_gpu::GpuError;
use ke_graph::GraphError;
use ke_play::PlayError;
use ke_render::RenderError;

/// Why the program ended early.
#[derive(Debug)]
pub enum Failure {
    /// Windows refused a window or a thread.
    System(Box<dyn Error + Send + Sync>),
    /// Neither game is installed, or not the one that was asked for.
    NoGame(Option<Game>),
    /// A file of the game that everything needs is missing or damaged.
    Files(ReadError),
    /// The running game can't go on.
    Play(PlayError),
    /// The graphics card, its driver or Direct3D failed.
    Gpu(GpuError),
    /// A mistake in the passes of a frame.
    Render(RenderError),
    /// `--validate` found this many mistakes. The log has them.
    Validation(usize),
    /// The program itself has a fault, and one of its threads stopped at it.
    Panic,
}

impl Failure {
    /// What the program returns to whoever started it.
    pub fn exit_code(&self) -> u8 {
        match self {
            // The C++ engine returns the same number. The wrapper for runs on the card allows no further ones after it.
            Self::Gpu(GpuError::DeviceRemoved { .. }) => 70,
            // What Rust programs return.
            Self::Panic => 101,
            Self::System(_)
            | Self::NoGame(_)
            | Self::Files(_)
            | Self::Play(_)
            | Self::Gpu(_)
            | Self::Render(_)
            | Self::Validation(_) => 1,
        }
    }

    /// What the player reads: what happened, and what helps.
    pub fn message(&self) -> String {
        match self {
            Self::Gpu(GpuError::DeviceRemoved { .. }) => String::from(
                "The game had to close because the graphics card or its driver stopped working.\n\n\
                 If this happens again, install the newest driver for your graphics card.",
            ),
            Self::Gpu(GpuError::NoAdapter(reasons)) => format!(
                "The game needs a graphics card with DirectX 12 Ultimate: GeForce RTX 20, Radeon RX 6000, Intel Arc, or \
                 newer.\n\nThis PC has: {reasons}"
            ),
            Self::Gpu(GpuError::OldWindows) => String::from(
                "The game needs Windows 10 22H2 or Windows 11 with the newest updates.\n\n\
                 Run Windows Update, then start the game again.",
            ),
            Self::Gpu(GpuError::Runtime { folder, .. }) => format!(
                "Files of the game are missing or damaged. Install the game again.\n\nThey belong in {}",
                folder.display()
            ),
            Self::NoGame(game) => format!(
                "{} not found on this PC.\n\nInstall it with Steam or GOG and start it once. If it is installed already, \
                 write its folder into the settings, as \"installs\": [\"D:\\\\Games\\\\swkotor\"], or start this program with \
                 --install and the folder.",
                match game {
                    Some(game) => format!("{game} was"),
                    None => format!("Neither {} nor {} was", Game::K1, Game::K2),
                }
            ),
            Self::Files(error) | Self::Play(PlayError::Files(error)) => format!(
                "A file of the installed game is missing or damaged. Let Steam or GOG check the files of the game.\n\n{error}"
            ),
            Self::Panic => String::from("The game had to close because of a fault in the program."),
            Self::System(_) | Self::Play(_) | Self::Gpu(_) | Self::Render(_) | Self::Validation(_) => {
                format!("The game had to close: {self}")
            }
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System(error) => write!(f, "{error}"),
            Self::NoGame(Some(game)) => write!(f, "{game} isn't installed"),
            Self::NoGame(None) => write!(f, "neither game is installed"),
            Self::Files(error) => write!(f, "{error}"),
            Self::Play(error) => write!(f, "{error}"),
            Self::Gpu(error) => write!(f, "{error}"),
            Self::Render(error) => write!(f, "{error}"),
            Self::Validation(count) => write!(f, "the debug layer found {count} mistakes"),
            Self::Panic => write!(f, "the program stopped at a fault of its own"),
        }
    }
}

impl From<GpuError> for Failure {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl From<RenderError> for Failure {
    fn from(error: RenderError) -> Self {
        match error {
            RenderError::Gpu(error) | RenderError::Graph(GraphError::Gpu(error)) => Self::Gpu(error),
            other => Self::Render(other),
        }
    }
}

impl From<GraphError> for Failure {
    fn from(error: GraphError) -> Self {
        RenderError::from(error).into()
    }
}

impl From<PlayError> for Failure {
    fn from(error: PlayError) -> Self {
        Self::Play(error)
    }
}

impl From<ReadError> for Failure {
    fn from(error: ReadError) -> Self {
        Self::Files(error)
    }
}

impl From<ke_platform::Error> for Failure {
    fn from(error: ke_platform::Error) -> Self {
        Self::System(error.into())
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::System(error.into())
    }
}
