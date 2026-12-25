//! The compact binary form, for saves and replays.
//!
//! A **document** starts with the names and versions of all types in it, is compressed, and ends with a check sum. So a
//! damaged file, one of another type and one from a newer program are refused, and an older version is converted.

use std::borrow::Cow;
use std::fmt;

use crate::compress::{compress, expand};
use crate::hash::hash_bytes;
use crate::versions::{Reach, Versions, definitions, layout};
use crate::{DecodeError, Decoder, Encoder, Reflect};

/// The first bytes of a document. The last one counts the versions of what is around the value.
const MARK: &[u8; 4] = b"KEB1";

/// Why a document can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// It isn't a document, or some of it is missing or was changed.
    Damaged,
    /// It holds another type, or a version that this program can't read.
    WrongType(Cow<'static, str>),
    /// A type refused a value in it.
    Refused(DecodeError),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Damaged => f.write_str("the file is damaged or cut off"),
            Self::WrongType(problem) => f.write_str(problem),
            Self::Refused(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Refused(error) = self { Some(error) } else { None }
    }
}

/// The value alone. Only the same program can read it again.
pub fn to_bytes<T: Reflect>(value: &T) -> Vec<u8> {
    let mut out = Encoder::new();
    value.encode(&mut out);
    out.into_bytes()
}

/// Reads what [`to_bytes`] gives.
///
/// # Errors
///
/// Fails when the bytes are damaged, or when some are left.
pub fn from_bytes<T: Reflect>(bytes: &[u8]) -> Result<T, DecodeError> {
    let mut input = Decoder::new(bytes);
    let value = T::decode(&mut input)?;
    finish(&input, value)
}

/// The value as a document.
pub fn to_document<T: Reflect>(value: &T) -> Vec<u8> {
    let mut out = Encoder::new();
    let types = definitions(T::describe(), Reach::Current);
    out.text(T::describe().name);
    out.count(types.len());
    for ty in types {
        out.text(ty.name);
        out.unsigned(ty.version.into());
        out.bytes(&layout(ty, ty.version).to_le_bytes());
    }
    value.encode(&mut out);
    let mut document = [MARK, compress(out.as_bytes()).as_slice()].concat();
    let sum = hash_bytes(&document);
    document.extend_from_slice(&sum.to_le_bytes());
    document
}

/// Reads a document, also one with older versions of its types.
///
/// # Errors
///
/// Fails when it is damaged, holds another type, or has a version that this program can't read.
pub fn from_document<T: Reflect>(bytes: &[u8]) -> Result<T, DocumentError> {
    let Some((document, sum)) = bytes.split_last_chunk() else { return Err(DocumentError::Damaged) };
    if hash_bytes(document) != u64::from_le_bytes(*sum) {
        return Err(DocumentError::Damaged);
    }
    let content = document.strip_prefix(MARK).and_then(|content| expand(content).ok()).ok_or(DocumentError::Damaged)?;
    let mut input = Decoder::new(&content);
    let versions = head::<T>(&mut input)?;
    let mut input = input.for_versions(&versions.older);
    let value = T::decode(&mut input).map_err(DocumentError::Refused)?;
    finish(&input, value).map_err(DocumentError::Refused)
}

/// Checks that every type of the document can be read.
fn head<T: Reflect>(input: &mut Decoder<'_>) -> Result<Versions, DocumentError> {
    let root = T::describe();
    let found = input.text().map_err(DocumentError::Refused)?;
    if found != root.name {
        let problem = format!("the file holds `{found}`; `{}` expected", root.name);
        return Err(DocumentError::WrongType(problem.into()));
    }
    let mut types = Vec::new();
    let mut layouts = Vec::new();
    for _ in 0..input.count().map_err(DocumentError::Refused)? {
        let name = input.text().map_err(DocumentError::Refused)?;
        types.push((name, u32::decode(input).map_err(DocumentError::Refused)?));
        layouts.push(input.array().map(u32::from_le_bytes).map_err(DocumentError::Refused)?);
    }
    let types = Versions::check(root, types).map_err(|problem| DocumentError::WrongType(problem.into()))?;
    for ((ty, version), stored) in types.iter().zip(layouts) {
        if layout(ty, *version) != stored {
            let problem = format!("`{}` was changed without a new version, so this file can't be read", ty.name);
            return Err(DocumentError::WrongType(problem.into()));
        }
    }
    Ok(Versions::from_checked(&types))
}

fn finish<T>(input: &Decoder<'_>, value: T) -> Result<T, DecodeError> {
    match input.remaining() {
        0 => Ok(value),
        left => Err(input.error(input.offset(), format!("{left} bytes are left at the end"))),
    }
}
