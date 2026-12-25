use std::fmt;
use std::sync::Arc;

/// A string of a script: bytes in the code page of the game's language, without a zero.
///
/// Copies share the bytes. Lengths and places in scripts count bytes, so a letter of an Asian language counts twice.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Text(Option<Arc<[u8]>>);

impl Text {
    /// The string in `bytes`, which ends at a zero or at the end.
    pub fn new(bytes: &[u8]) -> Self {
        let length = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
        // Nothing but `None` is empty, or the derived comparison would be wrong.
        Self((length > 0).then(|| bytes[..length].into()))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_deref().unwrap_or_default()
    }

    /// The number of bytes.
    pub fn len(&self) -> usize {
        self.as_bytes().len()
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// This string with `end` behind it.
    pub fn join(&self, end: &Self) -> Self {
        match (self.is_empty(), end.is_empty()) {
            (_, true) => self.clone(),
            (true, _) => end.clone(),
            _ => Self(Some([self.as_bytes(), end.as_bytes()].concat().into())),
        }
    }
}

/// For names and other ASCII text. Text that people read needs the code page of the game's language.
impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self::new(text.as_bytes())
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.as_bytes().escape_ascii(), f)
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{self}\"")
    }
}
