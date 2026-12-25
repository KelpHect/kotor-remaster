// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn QueryPerformanceCounter(lpperformancecount: *mut i64) -> windows_core::Result<()> {
    windows_core::import!("kernel32.dll" "system" fn QueryPerformanceCounter(_: *mut i64) -> windows_core::BOOL);
    unsafe { QueryPerformanceCounter(lpperformancecount) }.ok()
}
#[inline]
pub unsafe fn QueryPerformanceFrequency(lpfrequency: *mut i64) -> windows_core::Result<()> {
    windows_core::import!("kernel32.dll" "system" fn QueryPerformanceFrequency(_: *mut i64) -> windows_core::BOOL);
    unsafe { QueryPerformanceFrequency(lpfrequency) }.ok()
}
