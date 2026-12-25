use std::borrow::Cow;
use std::error::Error;
use std::fmt;

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, FormatError>;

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
