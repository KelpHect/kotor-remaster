use std::borrow::Cow;

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, FormatError>;

/// Why a file couldn't be read: its format, the place, and what is wrong there.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{format}, byte {offset}: {problem}")]
pub struct FormatError {
    /// The format, such as `GFF`.
    pub format: &'static str,
    /// Where in the file.
    pub offset: usize,
    /// What is wrong.
    pub problem: Cow<'static, str>,
}
