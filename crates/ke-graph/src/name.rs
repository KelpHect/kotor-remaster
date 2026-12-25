use std::fmt;

/// What a pass or a resource is called in messages, captures and timings.
///
/// Made from a text, or from a text and a number for one of several: `("shadow cascade", 2)`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Name {
    text: &'static str,
    number: Option<u32>,
}

impl From<&'static str> for Name {
    fn from(text: &'static str) -> Self {
        Self { text, number: None }
    }
}

impl From<(&'static str, u32)> for Name {
    fn from((text, number): (&'static str, u32)) -> Self {
        Self { text, number: Some(number) }
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.number {
            Some(number) => write!(f, "{} {number}", self.text),
            None => f.write_str(self.text),
        }
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{self}\"")
    }
}
