// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn K32GetMappedFileNameW(hprocess: super::super::Foundation::HANDLE, lpv: *const core::ffi::c_void, lpfilename: &mut [u16]) -> u32 {
    windows_core::import!("kernel32.dll" "system" fn K32GetMappedFileNameW(_: super::super::Foundation::HANDLE, _: *const core::ffi::c_void, _: windows_core::PWSTR, _: u32) -> u32);
    unsafe { K32GetMappedFileNameW(hprocess, lpv, windows_core::PWSTR(lpfilename.as_mut_ptr()), windows_core::count(lpfilename.len())) }
}
