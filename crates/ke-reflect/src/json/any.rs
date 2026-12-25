use std::fmt;

use super::{Json, JsonError};
use crate::{DecodeError, Decoder, Encoder, Kind, Reflect, Type};

/// Any JSON, for an argument whose type depends on another one, and for what comes from elsewhere.
#[derive(Clone, PartialEq, Eq)]
pub struct AnyJson(String);

impl AnyJson {
    /// Keeps a text, when it is JSON.
    ///
    /// # Errors
    ///
    /// Fails when it isn't.
    pub fn new(text: impl Into<String>) -> Result<Self, JsonError> {
        let text = text.into();
        Json::parse(&text)?;
        Ok(Self(text))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The JSON.
    pub fn parse(&self) -> Json<'_> {
        Json::parse(&self.0).expect("only JSON gets in")
    }
}

/// An object without anything in it.
impl Default for AnyJson {
    fn default() -> Self {
        Self("{}".to_owned())
    }
}

impl fmt::Display for AnyJson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for AnyJson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Reflect for AnyJson {
    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Json) }
    }

    fn encode(&self, out: &mut Encoder) {
        out.text(&self.0);
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let start = input.offset();
        let text = input.text()?;
        Self::new(text).map_err(|error| input.error(start, format!("this isn't JSON: {error}")))
    }
}
