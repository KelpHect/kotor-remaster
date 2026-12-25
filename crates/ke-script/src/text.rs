use std::fmt;
use std::sync::Arc;

use ke_reflect::{DecodeError, Decoder, Encoder, Kind, Reflect, Type};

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

/// In files every byte is the character with its number. English and the other western languages stay readable that way, and
/// every string comes back as it was.
impl Reflect for Text {
    fn describe() -> &'static Type {
        const {
            &Type {
                name: "Text",
                docs: "A string of a script. Each character stands for one byte.",
                ..Type::unnamed(Kind::Text)
            }
        }
    }

    fn encode(&self, out: &mut Encoder) {
        out.text(&self.as_bytes().iter().copied().map(char::from).collect::<String>());
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let start = input.offset();
        let bytes: Result<Vec<u8>, _> = input.text()?.chars().map(u8::try_from).collect();
        let bytes = bytes.ok().filter(|bytes| !bytes.contains(&0));
        bytes.map(|bytes| Self::new(&bytes)).ok_or_else(|| input.error(start, "a character stands for no byte"))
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
