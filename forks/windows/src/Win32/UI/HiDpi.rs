// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn AdjustWindowRectExForDpi(lprect: *mut super::super::Foundation::RECT, dwstyle: super::WindowsAndMessaging::WINDOW_STYLE, bmenu: bool, dwexstyle: super::WindowsAndMessaging::WINDOW_EX_STYLE, dpi: u32) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn AdjustWindowRectExForDpi(_: *mut super::super::Foundation::RECT, _: super::WindowsAndMessaging::WINDOW_STYLE, _: windows_core::BOOL, _: super::WindowsAndMessaging::WINDOW_EX_STYLE, _: u32) -> windows_core::BOOL);
    unsafe { AdjustWindowRectExForDpi(lprect, dwstyle, bmenu.into(), dwexstyle, dpi) }.ok()
}
#[inline]
pub unsafe fn GetDpiForWindow(hwnd: super::super::Foundation::HWND) -> u32 {
    windows_core::import!("user32.dll" "system" fn GetDpiForWindow(_: super::super::Foundation::HWND) -> u32);
    unsafe { GetDpiForWindow(hwnd) }
}
#[inline]
pub unsafe fn SetProcessDpiAwarenessContext(value: DPI_AWARENESS_CONTEXT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn SetProcessDpiAwarenessContext(_: DPI_AWARENESS_CONTEXT) -> windows_core::BOOL);
    unsafe { SetProcessDpiAwarenessContext(value) }.ok()
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DPI_AWARENESS_CONTEXT(pub *mut core::ffi::c_void);
impl DPI_AWARENESS_CONTEXT {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: DPI_AWARENESS_CONTEXT = DPI_AWARENESS_CONTEXT(-4 as _);
