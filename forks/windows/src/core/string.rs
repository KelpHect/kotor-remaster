use std::ffi::CStr;
use std::fmt;

use super::Param;

/// A pointer to a string of UTF-16 units that ends with zero, or null.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PCWSTR(pub *const u16);

impl PCWSTR {
    /// No string.
    #[inline]
    pub const fn null() -> Self {
        Self(std::ptr::null())
    }

    /// Whether there is no string.
    #[inline]
    pub const fn is_null(&self) -> bool {
        self.0.is_null()
    }

    /// The units before the zero.
    ///
    /// # Safety
    ///
    /// The pointer leads to units that end with zero. They stay there unchanged as long as the result is used.
    pub unsafe fn as_wide(&self) -> &[u16] {
        let mut length = 0;
        // SAFETY: the caller promises that every unit up to the zero can be read.
        unsafe {
            while *self.0.add(length) != 0 {
                length += 1;
            }
            std::slice::from_raw_parts(self.0, length)
        }
    }
}

/// Like [`PCWSTR`], for strings that Windows gives away.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PWSTR(pub *mut u16);

impl PWSTR {
    /// The units before the zero.
    ///
    /// # Safety
    ///
    /// The same as for [`PCWSTR::as_wide`].
    pub unsafe fn as_wide(&self) -> &[u16] {
        // SAFETY: the caller promises that everything up to the zero can be read and stays the same.
        unsafe { std::slice::from_raw_parts(self.0, PCWSTR(self.0).as_wide().len()) }
    }
}

/// A pointer to a string of bytes that ends with zero, or null.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PCSTR(pub *const u8);

impl PCSTR {
    /// No string.
    #[inline]
    pub const fn null() -> Self {
        Self(std::ptr::null())
    }

    /// The bytes before the zero.
    ///
    /// # Safety
    ///
    /// The pointer leads to bytes that end with zero. They stay there unchanged as long as the result is used.
    pub unsafe fn as_bytes(&self) -> &[u8] {
        // SAFETY: the caller promises what `CStr` asks for.
        unsafe { CStr::from_ptr(self.0.cast()) }.to_bytes()
    }
}

// SAFETY: the pointer itself. Whoever makes the call vouches for what it points to.
unsafe impl Param<Self> for PCWSTR {
    #[inline(always)]
    fn abi(&self) -> Self {
        *self
    }
}

// SAFETY: as above.
unsafe impl Param<Self> for PCSTR {
    #[inline(always)]
    fn abi(&self) -> Self {
        *self
    }
}

/// An owned string for calls that take a [`PCWSTR`]. Not the string handle of the Windows Runtime, in spite of the name.
#[derive(Clone, Eq, PartialEq)]
pub struct HSTRING(Vec<u16>);

impl fmt::Debug for HSTRING {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        String::from_utf16_lossy(&self.0).trim_end_matches('\0').fmt(f)
    }
}

impl<T: AsRef<str>> From<T> for HSTRING {
    fn from(text: T) -> Self {
        Self(text.as_ref().encode_utf16().chain([0]).collect())
    }
}

// SAFETY: a string that ends with zero, which this reference keeps alive.
unsafe impl Param<PCWSTR> for &HSTRING {
    #[inline]
    fn abi(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// A [`PCWSTR`] to a literal, converted at compile time.
#[macro_export]
macro_rules! w {
    ($text:literal) => {{
        const WIDE: &[u16; $crate::core::utf16_len($text) + 1] = &$crate::core::utf16($text);
        $crate::core::PCWSTR(WIDE.as_ptr())
    }};
}

/// How many UTF-16 units a string takes.
#[doc(hidden)]
pub const fn utf16_len(text: &str) -> usize {
    let (mut at, mut units) = (0, 0);
    while at < text.len() {
        let (code, next) = decode(text.as_bytes(), at);
        units += if code < 0x1_0000 { 1 } else { 2 };
        at = next;
    }
    units
}

/// The string in UTF-16, with zeros up to `N` units.
#[doc(hidden)]
pub const fn utf16<const N: usize>(text: &str) -> [u16; N] {
    let mut wide = [0; N];
    let (mut at, mut units) = (0, 0);
    while at < text.len() {
        let (code, next) = decode(text.as_bytes(), at);
        if code < 0x1_0000 {
            wide[units] = code as u16;
            units += 1;
        } else {
            wide[units] = 0xd800 + ((code - 0x1_0000) >> 10) as u16;
            wide[units + 1] = 0xdc00 + (code & 0x3ff) as u16;
            units += 2;
        }
        at = next;
    }
    wide
}

/// The character at `at` and where the next one starts. The bytes are those of a `str`, so every sequence is whole.
const fn decode(text: &[u8], at: usize) -> (u32, usize) {
    let first = text[at] as u32;
    let length = match first {
        0..0x80 => return (first, at + 1),
        0x80..0xe0 => 2,
        0xe0..0xf0 => 3,
        _ => 4,
    };
    let mut code = first & (0x7f >> length);
    let mut i = 1;
    while i < length {
        code = code << 6 | (text[at + i] & 0x3f) as u32;
        i += 1;
    }
    (code, at + length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_become_utf16() {
        macro_rules! same {
            ($text:literal) => {
                assert_eq!(utf16::<{ utf16_len($text) }>($text).to_vec(), $text.encode_utf16().collect::<Vec<_>>());
            };
        }
        same!("");
        same!("ke-window");
        same!("\u{7f}\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}");
        assert_eq!(utf16::<4>("a\u{e7}"), [0x61, 0xe7, 0, 0]);
    }

    #[test]
    fn strings_end_with_zero() {
        assert_eq!(HSTRING::from("ab").0, [0x61, 0x62, 0]);
        assert_eq!(HSTRING::from(String::new()).0, [0]);
    }

    #[test]
    fn a_pointer_gives_what_comes_before_the_zero() {
        for text in [[0x61, 0x62, 0, 0x63], [0; 4]] {
            let expected = text.split(|unit| *unit == 0).next().expect("a first part");
            let pointer = PCWSTR(text.as_ptr());
            // SAFETY: both strings have a zero.
            assert_eq!(unsafe { pointer.as_wide() }, expected);
        }
        assert!(PCWSTR::null().is_null());
    }
}
