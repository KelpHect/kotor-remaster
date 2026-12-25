use std::error::Error;
use std::fmt;

use ke_gpu::GpuError;

/// Why the program ended early.
#[derive(Debug)]
pub enum Failure {
    /// Windows refused a window or a thread.
    System(Box<dyn Error + Send + Sync>),
    /// The graphics card, its driver or Direct3D failed.
    Gpu(GpuError),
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
            Self::System(_) | Self::Gpu(_) | Self::Validation(_) => 1,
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
            Self::Panic => String::from("The game had to close because of a fault in the program."),
            Self::System(_) | Self::Gpu(_) | Self::Validation(_) => format!("The game had to close: {self}"),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System(error) => write!(f, "{error}"),
            Self::Gpu(error) => write!(f, "{error}"),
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
