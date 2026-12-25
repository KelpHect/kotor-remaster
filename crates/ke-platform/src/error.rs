use std::fmt;

/// A Windows function that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The function.
    pub call: &'static str,
    /// What Windows says about it.
    pub source: windows::core::Error,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed: {}", self.call, self.source)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Names the failing function on a system error.
pub(crate) trait Context<T> {
    fn during(self, call: &'static str) -> Result<T, Error>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn during(self, call: &'static str) -> Result<T, Error> {
        self.map_err(|source| Error { call, source })
    }
}
