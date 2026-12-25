use std::error::Error;
use std::{fmt, io};

use ke_formats::FormatError;

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, MovieError>;

/// What is wrong with a compressed picture or sound. Whoever knows the place makes a [`FormatError`] of it.
pub(crate) type Damage = &'static str;

/// Why a movie can't be opened or played on.
#[derive(Debug)]
pub enum MovieError {
    /// The file can't be read.
    Read(io::Error),
    /// The file is damaged, or it uses a part of the format that no movie of the games does.
    Format(FormatError),
}

impl fmt::Display for MovieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(_) => f.write_str("the movie can't be read"),
            Self::Format(error) => error.fmt(f),
        }
    }
}

impl Error for MovieError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::Format(_) => None,
        }
    }
}

impl From<io::Error> for MovieError {
    fn from(error: io::Error) -> Self {
        Self::Read(error)
    }
}

impl From<FormatError> for MovieError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}
