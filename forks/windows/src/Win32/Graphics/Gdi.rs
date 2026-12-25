// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn GetMonitorInfoW(hmonitor: HMONITOR, lpmi: *mut MONITORINFO) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn GetMonitorInfoW(_: HMONITOR, _: *mut MONITORINFO) -> windows_core::BOOL);
    unsafe { GetMonitorInfoW(hmonitor, lpmi) }
}
#[inline]
pub unsafe fn MonitorFromWindow(hwnd: super::super::Foundation::HWND, dwflags: MONITOR_FROM_FLAGS) -> HMONITOR {
    windows_core::import!("user32.dll" "system" fn MonitorFromWindow(_: super::super::Foundation::HWND, _: MONITOR_FROM_FLAGS) -> HMONITOR);
    unsafe { MonitorFromWindow(hwnd, dwflags) }
}
#[inline]
pub unsafe fn ValidateRect(hwnd: Option<super::super::Foundation::HWND>, lprect: Option<*const super::super::Foundation::RECT>) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn ValidateRect(_: super::super::Foundation::HWND, _: *const super::super::Foundation::RECT) -> windows_core::BOOL);
    unsafe { ValidateRect(hwnd.unwrap_or_default(), lprect.unwrap_or_default()) }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HBRUSH(pub *mut core::ffi::c_void);
impl HBRUSH {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HMONITOR(pub *mut core::ffi::c_void);
impl HMONITOR {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MONITORINFO {
    pub cbSize: u32,
    pub rcMonitor: super::super::Foundation::RECT,
    pub rcWork: super::super::Foundation::RECT,
    pub dwFlags: u32,
}
pub const MONITOR_DEFAULTTONEAREST: MONITOR_FROM_FLAGS = MONITOR_FROM_FLAGS(2);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MONITOR_FROM_FLAGS(pub u32);
