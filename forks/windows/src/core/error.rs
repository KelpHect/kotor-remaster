use std::ffi::c_void;
use std::fmt;
use std::num::NonZeroI32;
use std::ptr::null;

use super::import;

/// What a Windows call returns: negative numbers are failures, the others are kinds of success.
#[must_use]
#[repr(transparent)]
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub struct HRESULT(pub i32);

impl fmt::Debug for HRESULT {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HRESULT({:#010X})", self.0)
    }
}

impl HRESULT {
    /// Whether the call did what it was asked for.
    #[inline]
    pub const fn is_ok(self) -> bool {
        self.0 >= 0
    }

    /// The failure, if it is one.
    ///
    /// # Errors
    ///
    /// Fails with this code when it is negative.
    #[inline]
    pub const fn ok(self) -> Result<()> {
        match NonZeroI32::new(self.0) {
            Some(code) if code.get() < 0 => Err(Error(code)),
            _ => Ok(()),
        }
    }

    /// The value the call wrote, unless it failed.
    #[inline]
    pub(crate) fn map<T>(self, value: impl FnOnce() -> T) -> Result<T> {
        self.ok().map(|()| value())
    }

    /// As [`map`](Self::map), for a value that can still turn out to be missing.
    #[inline]
    pub(crate) fn and_then<T>(self, value: impl FnOnce() -> Result<T>) -> Result<T> {
        self.ok().and_then(|()| value())
    }
}

/// What calls for the registry return: 0 for success, or else the reason why not.
#[expect(non_camel_case_types, reason = "the name in Microsoft's crate")]
#[must_use]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WIN32_ERROR(pub u32);

/// The number for a failure inside of a program, such as 0xC0000005 for an access to memory that isn't there.
#[must_use]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NTSTATUS(pub i32);

/// A result with the error of a Windows call.
pub type Result<T> = std::result::Result<T, Error>;

/// A failed Windows call. Prints the text Windows has for the code, and the code.
///
/// Four bytes, and `Result<()>` too: zero, which is no failure, stands for `Ok`.
#[derive(Clone, Eq, PartialEq)]
pub struct Error(NonZeroI32);

impl Error {
    /// For a call that failed without saying why.
    const UNSPECIFIED: NonZeroI32 = NonZeroI32::new(0x8000_4005_u32 as i32).expect("E_FAIL is not zero");

    /// The error with this code. Success, which can't be one, becomes `E_FAIL`.
    #[inline]
    pub const fn from_hresult(code: HRESULT) -> Self {
        match NonZeroI32::new(code.0) {
            Some(code) => Self(code),
            None => Self(Self::UNSPECIFIED),
        }
    }

    /// The error of this thread's last call, for calls that report through `GetLastError`. Ask right after the call.
    pub fn from_thread() -> Self {
        let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        // The macro HRESULT_FROM_WIN32: codes above zero move into the range for Win32 errors.
        Self::from_hresult(HRESULT(if code > 0 { (code as u32 & 0xffff | 0x8007_0000) as i32 } else { code }))
    }

    /// The code the call returned.
    #[inline]
    pub const fn code(&self) -> HRESULT {
        HRESULT(self.0.get())
    }

    /// The text Windows has for the code, in the system's language. Empty when it has none, as for the codes of drivers and
    /// of the sound system.
    pub fn message(&self) -> String {
        import!("kernel32.dll" "system" fn FormatMessageW(_: u32, _: *const c_void, _: u32, _: u32, _: *mut u16, _: u32, _: *const c_void) -> u32);
        const FROM_SYSTEM: u32 = 0x1000;
        const IGNORE_INSERTS: u32 = 0x200;
        let mut text = [0; 2048];
        // SAFETY: the call writes at most as many units as it is told, which is the length of `text`. It reads no arguments
        // for the text's placeholders because it is told to ignore them.
        let length = unsafe {
            let flags = FROM_SYSTEM | IGNORE_INSERTS;
            FormatMessageW(flags, null(), self.0.get() as u32, 0, text.as_mut_ptr(), text.len() as u32, null())
        };
        String::from_utf16_lossy(&text[..length as usize]).trim_end().to_owned()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = self.message();
        let space = if message.is_empty() { "" } else { " " };
        write!(f, "{message}{space}({:#010X})", self.0)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Error({self})")
    }
}

impl std::error::Error for Error {}

/// A truth value of Windows: zero is false, everything else is true.
#[must_use]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BOOL(pub i32);

impl BOOL {
    /// The truth value.
    #[inline]
    pub const fn as_bool(self) -> bool {
        self.0 != 0
    }

    /// For calls that return false when they fail and tell the reason through `GetLastError`.
    ///
    /// # Errors
    ///
    /// Fails with the thread's last error when this is false.
    #[inline]
    pub fn ok(self) -> Result<()> {
        if self.as_bool() { Ok(()) } else { Err(Error::from_thread()) }
    }
}

impl From<bool> for BOOL {
    #[inline]
    fn from(value: bool) -> Self {
        Self(value.into())
    }
}
