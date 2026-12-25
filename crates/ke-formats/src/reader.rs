use std::borrow::Cow;

use ke_math::{Vec2, Vec3};

use crate::{FormatError, ResRef, Result};

/// Reads little-endian values one after the other from bytes that may be damaged or cut off.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    format: &'static str,
    bytes: &'a [u8],
    /// Where `bytes` starts in the file.
    start: usize,
    offset: usize,
}

impl<'a> Reader<'a> {
    /// Starts at the first byte. Errors name `format`.
    pub fn new(format: &'static str, bytes: &'a [u8]) -> Self {
        Self::part(format, bytes, 0)
    }

    /// Reads only the `bytes` that lie at `start` in a file. All positions still count from the start of the file.
    pub fn part(format: &'static str, bytes: &'a [u8], start: usize) -> Self {
        Self { format, bytes, start, offset: 0 }
    }

    /// Where the next read starts.
    pub fn offset(&self) -> usize {
        self.start + self.offset
    }

    /// How many bytes are left.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    /// A second reader of the same file that starts at `offset`.
    ///
    /// # Errors
    ///
    /// Fails when `offset` lies past the end.
    pub fn at(&self, offset: usize) -> Result<Self> {
        let end = self.start + self.bytes.len();
        if !(self.start..=end).contains(&offset) {
            return Err(self.error(format!("points to byte {offset} of {end}")));
        }
        Ok(Self { offset: offset - self.start, ..self.clone() })
    }

    /// An error at the current place.
    pub fn error(&self, problem: impl Into<Cow<'static, str>>) -> FormatError {
        FormatError { format: self.format, offset: self.offset(), problem: problem.into() }
    }

    /// The next `length` bytes.
    ///
    /// # Errors
    ///
    /// Fails when the file ends before.
    pub fn bytes(&mut self, length: usize) -> Result<&'a [u8]> {
        let Some(bytes) = self.bytes[self.offset..].get(..length) else {
            return Err(self.error(format!("{length} bytes expected, {} left", self.remaining())));
        };
        self.offset += length;
        Ok(bytes)
    }

    /// The next `N` bytes.
    ///
    /// # Errors
    ///
    /// Fails when the file ends before.
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some(bytes) = self.bytes[self.offset..].first_chunk() else {
            return Err(self.error(format!("{N} bytes expected, {} left", self.remaining())));
        };
        self.offset += N;
        Ok(*bytes)
    }

    /// A 32-bit count of items that take at least `item_size` bytes each in the rest of the file.
    ///
    /// Use it before reserving memory: a damaged count is refused instead of believed.
    ///
    /// # Errors
    ///
    /// Fails when that many items can't fit into what is left, or the file ends.
    pub fn count(&mut self, item_size: usize) -> Result<usize> {
        let start = self.clone();
        let count = self.u32()? as usize;
        if count.checked_mul(item_size).is_none_or(|bytes| bytes > self.remaining()) {
            return Err(start.error(format!("{count} items of {item_size} bytes don't fit into the file")));
        }
        Ok(count)
    }

    /// A 16-byte resource name.
    ///
    /// # Errors
    ///
    /// Fails when the file ends or the name isn't ASCII.
    pub fn resref(&mut self) -> Result<ResRef> {
        let start = self.clone();
        ResRef::from_bytes(&self.array::<16>()?).ok_or_else(|| start.error("the resource name isn't ASCII"))
    }

    /// Two floats.
    ///
    /// # Errors
    ///
    /// Fails when the file ends.
    pub fn vec2(&mut self) -> Result<Vec2> {
        Ok(Vec2::new(self.f32()?, self.f32()?))
    }

    /// Three floats.
    ///
    /// # Errors
    ///
    /// Fails when the file ends.
    pub fn vec3(&mut self) -> Result<Vec3> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
}

macro_rules! numbers {
    ($($name:ident)+) => {
        impl Reader<'_> {
            $(
                #[doc = concat!("The next `", stringify!($name), "`.")]
                ///
                /// # Errors
                ///
                /// Fails when the file ends.
                pub fn $name(&mut self) -> Result<$name> {
                    self.array().map($name::from_le_bytes)
                }
            )+
        }
    };
}

numbers! { u8 i8 u16 i16 u32 i32 u64 i64 f32 f64 }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_in_order_and_names_the_place_of_an_error() {
        let mut reader = Reader::new("TEST", &[1, 2, 0, 0, 0x80, 0x3f, 9]);
        assert_eq!(reader.u8(), Ok(1));
        assert_eq!(reader.u16(), Ok(2));
        assert_eq!(reader.at(2).and_then(|mut r| r.f32()), Ok(1.0));
        let error = reader.u64().expect_err("only four bytes are left");
        assert_eq!(error.to_string(), "TEST, byte 3: 8 bytes expected, 4 left");
        assert_eq!(reader.offset(), 3, "a failed read doesn't move");
    }

    #[test]
    fn refuses_counts_the_file_cannot_hold() {
        let two = [2, 0, 0, 0, 7, 7, 7, 7];
        assert_eq!(Reader::new("TEST", &two).count(2), Ok(2));
        assert!(Reader::new("TEST", &two).count(3).is_err());
        assert!(Reader::new("TEST", &[0xff; 8]).count(usize::MAX).is_err(), "the size may overflow");
    }

    #[test]
    fn refuses_places_past_the_end() {
        let reader = Reader::new("TEST", &[0; 4]);
        assert!(reader.at(4).is_ok());
        assert!(reader.at(5).is_err());
    }

    #[test]
    fn a_part_counts_from_the_start_of_the_file() {
        let mut part = Reader::part("TEST", &[1, 2, 3], 100);
        assert_eq!(part.u8(), Ok(1));
        assert_eq!(part.offset(), 101);
        assert_eq!(part.at(102).and_then(|mut r| r.u8()), Ok(3));
        assert!(part.at(99).is_err() && part.at(104).is_err());
        assert_eq!(part.u32().map_err(|error| error.offset), Err(101));
    }
}
