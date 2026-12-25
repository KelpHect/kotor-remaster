// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn CloseHandle(hobject: HANDLE) -> windows_core::Result<()> {
    windows_core::import!("kernel32.dll" "system" fn CloseHandle(_: HANDLE) -> windows_core::BOOL);
    unsafe { CloseHandle(hobject) }.ok()
}
#[inline]
pub unsafe fn LocalFree(hmem: Option<HLOCAL>) -> HLOCAL {
    windows_core::import!("kernel32.dll" "system" fn LocalFree(_: HLOCAL) -> HLOCAL);
    unsafe { LocalFree(hmem.unwrap_or_default()) }
}
pub const DXGI_STATUS_OCCLUDED: windows_core::HRESULT = windows_core::HRESULT(0x87A0001_u32 as _);
pub const ERROR_SUCCESS: WIN32_ERROR = WIN32_ERROR(0);
pub const EXCEPTION_ACCESS_VIOLATION: NTSTATUS = NTSTATUS(0xC0000005_u32 as _);
pub type FARPROC = Option<unsafe extern "system" fn() -> isize>;
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HANDLE(pub *mut core::ffi::c_void);
impl HANDLE {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
impl From<HWND> for HANDLE { #[inline] fn from(value: HWND) -> Self { Self(value.0) } }
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HINSTANCE(pub *mut core::ffi::c_void);
impl HINSTANCE {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0.is_null() }
}
impl From<HMODULE> for HINSTANCE { #[inline] fn from(value: HMODULE) -> Self { Self(value.0) } }
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HLOCAL(pub *mut core::ffi::c_void);
impl HLOCAL {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HMODULE(pub *mut core::ffi::c_void);
impl HMODULE {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0.is_null() }
}
impl From<HINSTANCE> for HMODULE { #[inline] fn from(value: HINSTANCE) -> Self { Self(value.0) } }
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HWND(pub *mut core::ffi::c_void);
impl HWND {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0.is_null() }
}
pub const INVALID_HANDLE_VALUE: HANDLE = HANDLE(-1 as _);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LPARAM(pub isize);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LRESULT(pub isize);
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LUID {
    pub LowPart: u32,
    pub HighPart: i32,
}
pub use windows_core::NTSTATUS;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WAIT_EVENT(pub u32);
pub const WAIT_OBJECT_0: WAIT_EVENT = WAIT_EVENT(0);
pub const WAIT_TIMEOUT: WAIT_EVENT = WAIT_EVENT(258);
pub use windows_core::WIN32_ERROR;
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WPARAM(pub usize);
