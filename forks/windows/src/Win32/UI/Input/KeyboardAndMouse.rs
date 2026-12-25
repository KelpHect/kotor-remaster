// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn MapVirtualKeyW(ucode: u32, umaptype: MAP_VIRTUAL_KEY_TYPE) -> u32 {
    windows_core::import!("user32.dll" "system" fn MapVirtualKeyW(_: u32, _: MAP_VIRTUAL_KEY_TYPE) -> u32);
    unsafe { MapVirtualKeyW(ucode, umaptype) }
}
#[inline]
pub unsafe fn ReleaseCapture() -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn ReleaseCapture() -> windows_core::BOOL);
    unsafe { ReleaseCapture() }.ok()
}
#[inline]
pub unsafe fn SetCapture(hwnd: super::super::super::Foundation::HWND) -> super::super::super::Foundation::HWND {
    windows_core::import!("user32.dll" "system" fn SetCapture(_: super::super::super::Foundation::HWND) -> super::super::super::Foundation::HWND);
    unsafe { SetCapture(hwnd) }
}
#[inline]
pub unsafe fn TrackMouseEvent(lpeventtrack: *mut TRACKMOUSEEVENT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn TrackMouseEvent(_: *mut TRACKMOUSEEVENT) -> windows_core::BOOL);
    unsafe { TrackMouseEvent(lpeventtrack) }.ok()
}
pub const MAPVK_VK_TO_VSC_EX: MAP_VIRTUAL_KEY_TYPE = MAP_VIRTUAL_KEY_TYPE(4);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MAP_VIRTUAL_KEY_TYPE(pub u32);
pub const TME_LEAVE: TRACKMOUSEEVENT_FLAGS = TRACKMOUSEEVENT_FLAGS(2);
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: u32,
    pub dwFlags: TRACKMOUSEEVENT_FLAGS,
    pub hwndTrack: super::super::super::Foundation::HWND,
    pub dwHoverTime: u32,
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TRACKMOUSEEVENT_FLAGS(pub u32);
windows_core::flags!(TRACKMOUSEEVENT_FLAGS);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VIRTUAL_KEY(pub u16);
pub const VK_DELETE: VIRTUAL_KEY = VIRTUAL_KEY(46);
pub const VK_DOWN: VIRTUAL_KEY = VIRTUAL_KEY(40);
pub const VK_INSERT: VIRTUAL_KEY = VIRTUAL_KEY(45);
pub const VK_PRIOR: VIRTUAL_KEY = VIRTUAL_KEY(33);
pub const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(13);
