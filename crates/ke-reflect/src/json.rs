//! JSON for files that people and agents write, and for the answers of tools.
//!
//! Fields are written in the order of their definition, so that two versions of a file can be compared line by line. A
//! field that the type doesn't have, a missing one without a default and a number outside of its range are errors. Each
//! names the line, the path to the field and what is allowed.
//!
//! A **document** also says which type it holds, and in which version, so that it can be read when the type has changed:
//!
//! ```json
//! {
//!   "$type": "Scene",
//!   "$versions": {"Scene": 2, "Light": 3},
//!   "lights": []
//! }
//! ```
//!
//! `$versions` lists the type of the document and every type inside it that is past its first version.

mod any;
mod parse;
mod read;
mod schema;
mod write;

use std::fmt;

pub use any::AnyJson;
pub use parse::{Json, JsonValue};
pub(crate) use read::{encode, encode_key};
pub use schema::{document_schema, schema, schema_alone};
pub use write::JsonWriter;
pub(crate) use write::key_name;

use crate::versions::Versions;
use crate::{Decoder, Encoder, Reflect};

/// Why a JSON text was refused. It lists the first fifty problems, so that few attempts are enough to solve them all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// At least one.
    pub problems: Vec<Problem>,
}

/// One thing that is wrong in a JSON text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The line in the text, starting with 1.
    pub line: u32,
    /// The path to the field, such as `lights[2].intensity`. Empty for the whole text.
    pub path: String,
    /// What is wrong and what would be right.
    pub text: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: ", self.line)?;
        if !self.path.is_empty() {
            write!(f, "{}: ", self.path)?;
        }
        f.write_str(&self.text)
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, problem) in self.problems.iter().enumerate() {
            let separator = if index == 0 { "" } else { "\n" };
            write!(f, "{separator}{problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for JsonError {}

impl From<Problem> for JsonError {
    fn from(problem: Problem) -> Self {
        Self { problems: vec![problem] }
    }
}

/// The value on one line.
pub fn to_line<T: Reflect>(value: &T) -> String {
    let mut writer = JsonWriter::one_line();
    writer.value(value);
    writer.finish()
}

/// The value with one field per line.
pub fn to_text<T: Reflect>(value: &T) -> String {
    let mut writer = JsonWriter::in_lines();
    writer.value(value);
    writer.finish()
}

/// Reads a value.
///
/// # Errors
///
/// Fails when the text isn't JSON or doesn't fit the type.
pub fn from_text<T: Reflect>(text: &str) -> Result<T, JsonError> {
    Json::parse(text)?.read()
}

/// The value as a document that says which type and version it holds.
///
/// # Panics
///
/// Panics when the type isn't a struct with named fields, because a document is a JSON object.
pub fn to_document<T: Reflect>(value: &T) -> String {
    let mut out = Encoder::new();
    value.encode(&mut out);
    let mut writer = JsonWriter::in_lines();
    write::document(T::describe(), &mut Decoder::new(out.as_bytes()), &mut writer);
    let mut text = writer.finish();
    text.push('\n');
    text
}

/// Reads a document, also one with older versions of its types.
///
/// # Errors
///
/// Fails when the text isn't JSON, holds another type or a version that this program can't read, or doesn't fit the
/// type.
pub fn from_document<T: Reflect>(text: &str) -> Result<T, JsonError> {
    let mut json = Json::parse(text)?;
    let versions = read::take_head(T::describe(), &mut json)?;
    read::value(&json, &versions)
}

impl Json<'_> {
    /// Reads the value that this part of a text holds.
    ///
    /// # Errors
    ///
    /// Fails when it doesn't fit the type.
    pub fn read<T: Reflect>(&self) -> Result<T, JsonError> {
        read::value(self, &Versions::default())
    }
}
