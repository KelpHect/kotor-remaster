//! What every binding builds on: result codes, interface pointers and strings.

mod error;
mod interface;
mod macros;
mod string;

pub use error::{BOOL, Error, HRESULT, NTSTATUS, Result, WIN32_ERROR};
pub(crate) use interface::extends;
pub use interface::{Extends, GUID, IUnknown, IUnknown_Vtbl, Interface, Param, Pass, count, from_abi, written};
pub(crate) use macros::{flags, free_threaded, import, interface, zeroed};
pub use string::{HSTRING, PCSTR, PCWSTR, PWSTR, utf16, utf16_len};

pub use crate::w;
