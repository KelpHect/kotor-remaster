use std::borrow::Cow;
use std::fmt;

use crate::Type;

/// How deep values may lie inside each other. More than any type needs, and little enough for the stack.
const MAX_DEPTH: u32 = 100;

/// Why stored bytes can't be read: the place, and what is wrong there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// Where the refused value starts.
    pub offset: usize,
    /// What is wrong.
    pub problem: Cow<'static, str>,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "byte {}: {}", self.offset, self.problem)
    }
}

impl std::error::Error for DecodeError {}

/// Reads the bytes of an [`Encoder`](crate::Encoder) again. They may be damaged or cut off.
#[derive(Clone, Debug)]
pub struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
    depth: u32,
    versions: &'a [(&'static str, u32)],
}

impl<'a> Decoder<'a> {
    /// Starts at the first byte. Every type has its current version.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self::with_versions(bytes, &[])
    }

    /// Starts at the first byte. `versions` names the types that have an older version in these bytes.
    pub fn with_versions(bytes: &'a [u8], versions: &'a [(&'static str, u32)]) -> Self {
        Self { bytes, offset: 0, depth: 0, versions }
    }

    /// Goes on from here with other versions.
    pub(crate) fn for_versions<'b>(&self, versions: &'b [(&'static str, u32)]) -> Decoder<'b>
    where
        'a: 'b,
    {
        Decoder { versions, ..*self }
    }

    /// The version that a type has in these bytes.
    pub fn version_of(&self, ty: &Type) -> u32 {
        self.versions.iter().find(|(name, _)| *name == ty.name).map_or(ty.version, |(_, version)| *version)
    }

    /// Where the next value starts.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// How many bytes are left.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    /// An error about the value that starts at `offset`.
    pub fn error(&self, offset: usize, problem: impl Into<Cow<'static, str>>) -> DecodeError {
        DecodeError { offset, problem: problem.into() }
    }

    /// The error for a path that names a part the value doesn't have.
    pub fn no_part(&self) -> DecodeError {
        self.error(self.offset, "the path leads to a part that isn't there")
    }

    /// The error for a variant number that the enum doesn't have.
    pub fn no_variant(&self, offset: usize, number: u64) -> DecodeError {
        self.error(offset, format!("there is no variant {number}"))
    }

    /// The next byte.
    ///
    /// # Errors
    ///
    /// Fails at the end.
    #[inline]
    pub fn byte(&mut self) -> Result<u8, DecodeError> {
        self.array::<1>().map(|[byte]| byte)
    }

    /// The next `N` bytes.
    ///
    /// # Errors
    ///
    /// Fails when fewer are left.
    #[inline]
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let Some(bytes) = self.bytes[self.offset..].first_chunk() else { return Err(self.cut_off(N)) };
        self.offset += N;
        Ok(*bytes)
    }

    /// The next `length` bytes.
    ///
    /// # Errors
    ///
    /// Fails when fewer are left.
    #[inline]
    pub fn bytes(&mut self, length: usize) -> Result<&'a [u8], DecodeError> {
        let Some(bytes) = self.bytes[self.offset..].get(..length) else { return Err(self.cut_off(length)) };
        self.offset += length;
        Ok(bytes)
    }

    /// The next whole number that isn't negative.
    ///
    /// # Errors
    ///
    /// Fails at the end, or when the number needs more than 64 bits.
    #[inline]
    pub fn unsigned(&mut self) -> Result<u64, DecodeError> {
        let start = self.offset;
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            let bits = u64::from(byte & 0x7f);
            if bits << shift >> shift != bits {
                break;
            }
            value |= bits << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(self.error(start, "the number needs more than 64 bits"))
    }

    /// The next whole number.
    ///
    /// # Errors
    ///
    /// Fails at the end, or when the number needs more than 64 bits.
    #[inline]
    pub fn signed(&mut self) -> Result<i64, DecodeError> {
        let value = self.unsigned()?;
        Ok((value >> 1).cast_signed() ^ -(value & 1).cast_signed())
    }

    /// The number of items that follow. Every item takes a byte at least, so a damaged number is refused here.
    ///
    /// # Errors
    ///
    /// Fails when that many items don't fit into what is left.
    #[inline]
    pub fn count(&mut self) -> Result<usize, DecodeError> {
        let start = self.offset;
        let count = self.unsigned()?;
        match usize::try_from(count) {
            Ok(count) if count <= self.remaining() => Ok(count),
            _ => Err(self.error(start, format!("{count} items don't fit into the {} bytes left", self.remaining()))),
        }
    }

    /// The next text.
    ///
    /// # Errors
    ///
    /// Fails when it is cut off or isn't UTF-8.
    #[inline]
    pub fn text(&mut self) -> Result<&'a str, DecodeError> {
        let start = self.offset;
        let length = self.count()?;
        std::str::from_utf8(self.bytes(length)?).map_err(|_| self.error(start, "the text isn't valid UTF-8"))
    }

    /// Reads a value that lies inside another one of any type. A chain of such values can't exhaust the stack.
    ///
    /// # Errors
    ///
    /// Fails when `read` does, or when the values lie too deep.
    #[inline]
    pub fn inside<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, DecodeError>) -> Result<T, DecodeError> {
        if self.depth == MAX_DEPTH {
            return Err(self.error(self.offset, format!("values lie more than {MAX_DEPTH} levels deep")));
        }
        self.depth += 1;
        let value = read(self);
        self.depth -= 1;
        value
    }

    /// The bytes from here to where another reader of the same bytes stands.
    pub(crate) fn until(&self, end: &Self) -> &'a [u8] {
        &self.bytes[self.offset..end.offset]
    }

    fn cut_off(&self, length: usize) -> DecodeError {
        self.error(self.offset, format!("{length} bytes expected, {} left", self.remaining()))
    }
}
