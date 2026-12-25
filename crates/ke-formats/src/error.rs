use std::borrow::Cow;
use std::error::Error;
use std::path::PathBuf;
use std::{fmt, io};

use crate::ResId;

/// Shorthand for results of this crate.
pub type Result<T, E = FormatError> = std::result::Result<T, E>;

/// Why a file couldn't be read: its format, the place, and what is wrong there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError {
    /// The format, such as `GFF`.
    pub format: &'static str,
    /// Where in the file.
    pub offset: usize,
    /// What is wrong.
    pub problem: Cow<'static, str>,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, byte {}: {}", self.format, self.offset, self.problem)
    }
}

impl Error for FormatError {}

/// Why something of an install couldn't be read.
#[derive(Debug)]
pub enum ReadError {
    /// Windows couldn't open or read a file.
    File {
        /// The file.
        path: PathBuf,
        /// What Windows says.
        cause: io::Error,
    },
    /// A file is damaged, cut off or of another format.
    Format {
        /// The file. For one inside an archive, its name follows the archive's path.
        path: PathBuf,
        /// What is wrong with it.
        cause: FormatError,
    },
    /// Nothing that is mounted holds this resource.
    Missing(ResId),
    /// The folder holds neither of the two games.
    NoGame(PathBuf),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path, cause } => write!(f, "{}: {cause}", path.display()),
            Self::Format { path, cause } => write!(f, "{}: {cause}", path.display()),
            Self::Missing(id) => write!(f, "{id} is in none of the mounted archives and folders"),
            Self::NoGame(path) => {
                write!(f, "{}: there is no Knights of the Old Republic in this folder", path.display())
            }
        }
    }
}

impl Error for ReadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::File { cause, .. } => Some(cause),
            Self::Format { cause, .. } => Some(cause),
            Self::Missing(_) | Self::NoGame(_) => None,
        }
    }
}
