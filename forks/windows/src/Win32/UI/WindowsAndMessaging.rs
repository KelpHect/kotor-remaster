// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn ClipCursor(lprect: Option<*const super::super::Foundation::RECT>) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn ClipCursor(_: *const super::super::Foundation::RECT) -> windows_core::BOOL);
    unsafe { ClipCursor(lprect.unwrap_or_default()) }.ok()
}
#[inline]
pub unsafe fn CreateIconIndirect(piconinfo: *const ICONINFO) -> windows_core::Result<HICON> {
    windows_core::import!("user32.dll" "system" fn CreateIconIndirect(_: *const ICONINFO) -> HICON);
    let result__ = unsafe { CreateIconIndirect(piconinfo) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
#[inline]
pub unsafe fn CreateWindowExW<P1, P2>(dwexstyle: WINDOW_EX_STYLE, lpclassname: P1, lpwindowname: P2, dwstyle: WINDOW_STYLE, x: i32, y: i32, nwidth: i32, nheight: i32, hwndparent: Option<super::super::Foundation::HWND>, hmenu: Option<HMENU>, hinstance: Option<super::super::Foundation::HINSTANCE>, lpparam: Option<*const core::ffi::c_void>) -> windows_core::Result<super::super::Foundation::HWND>
where
    P1: windows_core::Param<windows_core::PCWSTR>,
    P2: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("user32.dll" "system" fn CreateWindowExW(_: WINDOW_EX_STYLE, _: windows_core::PCWSTR, _: windows_core::PCWSTR, _: WINDOW_STYLE, _: i32, _: i32, _: i32, _: i32, _: super::super::Foundation::HWND, _: HMENU, _: super::super::Foundation::HINSTANCE, _: *const core::ffi::c_void) -> super::super::Foundation::HWND);
    let result__ = unsafe { CreateWindowExW(dwexstyle, lpclassname.abi(), lpwindowname.abi(), dwstyle, x, y, nwidth, nheight, hwndparent.unwrap_or_default(), hmenu.unwrap_or_default(), hinstance.unwrap_or_default(), lpparam.unwrap_or_default()) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
#[inline]
pub unsafe fn DefWindowProcW(hwnd: super::super::Foundation::HWND, msg: u32, wparam: super::super::Foundation::WPARAM, lparam: super::super::Foundation::LPARAM) -> super::super::Foundation::LRESULT {
    windows_core::import!("user32.dll" "system" fn DefWindowProcW(_: super::super::Foundation::HWND, _: u32, _: super::super::Foundation::WPARAM, _: super::super::Foundation::LPARAM) -> super::super::Foundation::LRESULT);
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
#[inline]
pub unsafe fn DestroyIcon(hicon: HICON) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn DestroyIcon(_: HICON) -> windows_core::BOOL);
    unsafe { DestroyIcon(hicon) }.ok()
}
#[inline]
pub unsafe fn DestroyWindow(hwnd: super::super::Foundation::HWND) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn DestroyWindow(_: super::super::Foundation::HWND) -> windows_core::BOOL);
    unsafe { DestroyWindow(hwnd) }.ok()
}
#[inline]
pub unsafe fn DispatchMessageW(lpmsg: *const MSG) -> super::super::Foundation::LRESULT {
    windows_core::import!("user32.dll" "system" fn DispatchMessageW(_: *const MSG) -> super::super::Foundation::LRESULT);
    unsafe { DispatchMessageW(lpmsg) }
}
#[inline]
pub unsafe fn GetClientRect(hwnd: super::super::Foundation::HWND, lprect: *mut super::super::Foundation::RECT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn GetClientRect(_: super::super::Foundation::HWND, _: *mut super::super::Foundation::RECT) -> windows_core::BOOL);
    unsafe { GetClientRect(hwnd, lprect) }.ok()
}
#[inline]
pub unsafe fn GetCursorPos(lppoint: *mut super::super::Foundation::POINT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn GetCursorPos(_: *mut super::super::Foundation::POINT) -> windows_core::BOOL);
    unsafe { GetCursorPos(lppoint) }.ok()
}
#[inline]
pub unsafe fn GetForegroundWindow() -> super::super::Foundation::HWND {
    windows_core::import!("user32.dll" "system" fn GetForegroundWindow() -> super::super::Foundation::HWND);
    unsafe { GetForegroundWindow() }
}
#[inline]
pub unsafe fn GetIconInfo(hicon: HICON, piconinfo: *mut ICONINFO) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn GetIconInfo(_: HICON, _: *mut ICONINFO) -> windows_core::BOOL);
    unsafe { GetIconInfo(hicon, piconinfo) }.ok()
}
#[inline]
pub unsafe fn GetMessageW(lpmsg: *mut MSG, hwnd: Option<super::super::Foundation::HWND>, wmsgfiltermin: u32, wmsgfiltermax: u32) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn GetMessageW(_: *mut MSG, _: super::super::Foundation::HWND, _: u32, _: u32) -> windows_core::BOOL);
    unsafe { GetMessageW(lpmsg, hwnd.unwrap_or_default(), wmsgfiltermin, wmsgfiltermax) }
}
#[inline]
pub unsafe fn GetSystemMetrics(nindex: SYSTEM_METRICS_INDEX) -> i32 {
    windows_core::import!("user32.dll" "system" fn GetSystemMetrics(_: SYSTEM_METRICS_INDEX) -> i32);
    unsafe { GetSystemMetrics(nindex) }
}
#[inline]
pub unsafe fn GetWindowLongPtrW(hwnd: super::super::Foundation::HWND, nindex: WINDOW_LONG_PTR_INDEX) -> isize {
    windows_core::import!("user32.dll" "system" fn GetWindowLongPtrW(_: super::super::Foundation::HWND, _: WINDOW_LONG_PTR_INDEX) -> isize);
    unsafe { GetWindowLongPtrW(hwnd, nindex) }
}
#[inline]
pub unsafe fn GetWindowPlacement(hwnd: super::super::Foundation::HWND, lpwndpl: *mut WINDOWPLACEMENT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn GetWindowPlacement(_: super::super::Foundation::HWND, _: *mut WINDOWPLACEMENT) -> windows_core::BOOL);
    unsafe { GetWindowPlacement(hwnd, lpwndpl) }.ok()
}
#[inline]
pub unsafe fn GetWindowRect(hwnd: super::super::Foundation::HWND, lprect: *mut super::super::Foundation::RECT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn GetWindowRect(_: super::super::Foundation::HWND, _: *mut super::super::Foundation::RECT) -> windows_core::BOOL);
    unsafe { GetWindowRect(hwnd, lprect) }.ok()
}
#[inline]
pub unsafe fn IsIconic(hwnd: super::super::Foundation::HWND) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn IsIconic(_: super::super::Foundation::HWND) -> windows_core::BOOL);
    unsafe { IsIconic(hwnd) }
}
#[inline]
pub unsafe fn IsWindow(hwnd: Option<super::super::Foundation::HWND>) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn IsWindow(_: super::super::Foundation::HWND) -> windows_core::BOOL);
    unsafe { IsWindow(hwnd.unwrap_or_default()) }
}
#[inline]
pub unsafe fn IsWindowVisible(hwnd: super::super::Foundation::HWND) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn IsWindowVisible(_: super::super::Foundation::HWND) -> windows_core::BOOL);
    unsafe { IsWindowVisible(hwnd) }
}
#[inline]
pub unsafe fn LoadCursorW<P1>(hinstance: Option<super::super::Foundation::HINSTANCE>, lpcursorname: P1) -> windows_core::Result<HCURSOR>
where
    P1: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("user32.dll" "system" fn LoadCursorW(_: super::super::Foundation::HINSTANCE, _: windows_core::PCWSTR) -> HCURSOR);
    let result__ = unsafe { LoadCursorW(hinstance.unwrap_or_default(), lpcursorname.abi()) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
#[inline]
pub unsafe fn MessageBoxW<P1, P2>(hwnd: Option<super::super::Foundation::HWND>, lptext: P1, lpcaption: P2, utype: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT
where
    P1: windows_core::Param<windows_core::PCWSTR>,
    P2: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("user32.dll" "system" fn MessageBoxW(_: super::super::Foundation::HWND, _: windows_core::PCWSTR, _: windows_core::PCWSTR, _: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT);
    unsafe { MessageBoxW(hwnd.unwrap_or_default(), lptext.abi(), lpcaption.abi(), utype) }
}
#[inline]
pub unsafe fn PostMessageW(hwnd: Option<super::super::Foundation::HWND>, msg: u32, wparam: super::super::Foundation::WPARAM, lparam: super::super::Foundation::LPARAM) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn PostMessageW(_: super::super::Foundation::HWND, _: u32, _: super::super::Foundation::WPARAM, _: super::super::Foundation::LPARAM) -> windows_core::BOOL);
    unsafe { PostMessageW(hwnd.unwrap_or_default(), msg, wparam, lparam) }.ok()
}
#[inline]
pub unsafe fn PostThreadMessageW(idthread: u32, msg: u32, wparam: super::super::Foundation::WPARAM, lparam: super::super::Foundation::LPARAM) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn PostThreadMessageW(_: u32, _: u32, _: super::super::Foundation::WPARAM, _: super::super::Foundation::LPARAM) -> windows_core::BOOL);
    unsafe { PostThreadMessageW(idthread, msg, wparam, lparam) }.ok()
}
#[inline]
pub unsafe fn RegisterClassExW(param0: *const WNDCLASSEXW) -> u16 {
    windows_core::import!("user32.dll" "system" fn RegisterClassExW(_: *const WNDCLASSEXW) -> u16);
    unsafe { RegisterClassExW(param0) }
}
#[inline]
pub unsafe fn SendMessageW(hwnd: super::super::Foundation::HWND, msg: u32, wparam: Option<super::super::Foundation::WPARAM>, lparam: Option<super::super::Foundation::LPARAM>) -> super::super::Foundation::LRESULT {
    windows_core::import!("user32.dll" "system" fn SendMessageW(_: super::super::Foundation::HWND, _: u32, _: super::super::Foundation::WPARAM, _: super::super::Foundation::LPARAM) -> super::super::Foundation::LRESULT);
    unsafe { SendMessageW(hwnd, msg, wparam.unwrap_or_default(), lparam.unwrap_or_default()) }
}
#[inline]
pub unsafe fn SetCursor(hcursor: Option<HCURSOR>) -> HCURSOR {
    windows_core::import!("user32.dll" "system" fn SetCursor(_: HCURSOR) -> HCURSOR);
    unsafe { SetCursor(hcursor.unwrap_or_default()) }
}
#[inline]
pub unsafe fn SetCursorPos(x: i32, y: i32) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn SetCursorPos(_: i32, _: i32) -> windows_core::BOOL);
    unsafe { SetCursorPos(x, y) }.ok()
}
#[inline]
pub unsafe fn SetForegroundWindow(hwnd: super::super::Foundation::HWND) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn SetForegroundWindow(_: super::super::Foundation::HWND) -> windows_core::BOOL);
    unsafe { SetForegroundWindow(hwnd) }
}
#[inline]
pub unsafe fn SetWindowLongPtrW(hwnd: super::super::Foundation::HWND, nindex: WINDOW_LONG_PTR_INDEX, dwnewlong: isize) -> isize {
    windows_core::import!("user32.dll" "system" fn SetWindowLongPtrW(_: super::super::Foundation::HWND, _: WINDOW_LONG_PTR_INDEX, _: isize) -> isize);
    unsafe { SetWindowLongPtrW(hwnd, nindex, dwnewlong) }
}
#[inline]
pub unsafe fn SetWindowPlacement(hwnd: super::super::Foundation::HWND, lpwndpl: *const WINDOWPLACEMENT) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn SetWindowPlacement(_: super::super::Foundation::HWND, _: *const WINDOWPLACEMENT) -> windows_core::BOOL);
    unsafe { SetWindowPlacement(hwnd, lpwndpl) }.ok()
}
#[inline]
pub unsafe fn SetWindowPos(hwnd: super::super::Foundation::HWND, hwndinsertafter: Option<super::super::Foundation::HWND>, x: i32, y: i32, cx: i32, cy: i32, uflags: SET_WINDOW_POS_FLAGS) -> windows_core::Result<()> {
    windows_core::import!("user32.dll" "system" fn SetWindowPos(_: super::super::Foundation::HWND, _: super::super::Foundation::HWND, _: i32, _: i32, _: i32, _: i32, _: SET_WINDOW_POS_FLAGS) -> windows_core::BOOL);
    unsafe { SetWindowPos(hwnd, hwndinsertafter.unwrap_or_default(), x, y, cx, cy, uflags) }.ok()
}
#[inline]
pub unsafe fn ShowWindow(hwnd: super::super::Foundation::HWND, ncmdshow: SHOW_WINDOW_CMD) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn ShowWindow(_: super::super::Foundation::HWND, _: SHOW_WINDOW_CMD) -> windows_core::BOOL);
    unsafe { ShowWindow(hwnd, ncmdshow) }
}
#[inline]
pub unsafe fn TranslateMessage(lpmsg: *const MSG) -> windows_core::BOOL {
    windows_core::import!("user32.dll" "system" fn TranslateMessage(_: *const MSG) -> windows_core::BOOL);
    unsafe { TranslateMessage(lpmsg) }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CREATESTRUCTW {
    pub lpCreateParams: *mut core::ffi::c_void,
    pub hInstance: super::super::Foundation::HINSTANCE,
    pub hMenu: HMENU,
    pub hwndParent: super::super::Foundation::HWND,
    pub cy: i32,
    pub cx: i32,
    pub y: i32,
    pub x: i32,
    pub style: i32,
    pub lpszName: windows_core::PCWSTR,
    pub lpszClass: windows_core::PCWSTR,
    pub dwExStyle: WINDOW_EX_STYLE,
}
windows_core::zeroed!(CREATESTRUCTW);
pub const CW_USEDEFAULT: i32 = -2147483648;
pub const GWLP_USERDATA: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(-21);
pub const GWL_EXSTYLE: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(-20);
pub const GWL_STYLE: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(-16);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HCURSOR(pub *mut core::ffi::c_void);
impl HCURSOR {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HICON(pub *mut core::ffi::c_void);
impl HICON {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
impl From<HCURSOR> for HICON { #[inline] fn from(value: HCURSOR) -> Self { Self(value.0) } }
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HMENU(pub *mut core::ffi::c_void);
impl HMENU {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
pub const HTCLIENT: u32 = 1;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ICONINFO {
    pub fIcon: windows_core::BOOL,
    pub xHotspot: u32,
    pub yHotspot: u32,
    pub hbmMask: super::super::Graphics::Gdi::HBITMAP,
    pub hbmColor: super::super::Graphics::Gdi::HBITMAP,
}
pub const IDC_ARROW: windows_core::PCWSTR = windows_core::PCWSTR(32512 as _);
pub const MB_ICONERROR: MESSAGEBOX_STYLE = MESSAGEBOX_STYLE(16);
pub const MB_OK: MESSAGEBOX_STYLE = MESSAGEBOX_STYLE(0);
pub const MB_SETFOREGROUND: MESSAGEBOX_STYLE = MESSAGEBOX_STYLE(65536);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MESSAGEBOX_RESULT(pub i32);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MESSAGEBOX_STYLE(pub u32);
windows_core::flags!(MESSAGEBOX_STYLE);
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MSG {
    pub hwnd: super::super::Foundation::HWND,
    pub message: u32,
    pub wParam: super::super::Foundation::WPARAM,
    pub lParam: super::super::Foundation::LPARAM,
    pub time: u32,
    pub pt: super::super::Foundation::POINT,
}
pub const SC_KEYMENU: u32 = 61696;
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SET_WINDOW_POS_FLAGS(pub u32);
windows_core::flags!(SET_WINDOW_POS_FLAGS);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SHOW_WINDOW_CMD(pub i32);
pub const SIZE_MINIMIZED: u32 = 1;
pub const SIZE_RESTORED: u32 = 0;
pub const SM_CXSCREEN: SYSTEM_METRICS_INDEX = SYSTEM_METRICS_INDEX(0);
pub const SM_CXVIRTUALSCREEN: SYSTEM_METRICS_INDEX = SYSTEM_METRICS_INDEX(78);
pub const SM_CYSCREEN: SYSTEM_METRICS_INDEX = SYSTEM_METRICS_INDEX(1);
pub const SM_CYVIRTUALSCREEN: SYSTEM_METRICS_INDEX = SYSTEM_METRICS_INDEX(79);
pub const SWP_FRAMECHANGED: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(32);
pub const SWP_NOACTIVATE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(16);
pub const SWP_NOMOVE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(2);
pub const SWP_NOOWNERZORDER: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(512);
pub const SWP_NOSIZE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(1);
pub const SWP_NOZORDER: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(4);
pub const SW_HIDE: SHOW_WINDOW_CMD = SHOW_WINDOW_CMD(0);
pub const SW_SHOW: SHOW_WINDOW_CMD = SHOW_WINDOW_CMD(5);
pub const SW_SHOWNA: SHOW_WINDOW_CMD = SHOW_WINDOW_CMD(8);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SYSTEM_METRICS_INDEX(pub i32);
pub const WHEEL_DELTA: u32 = 120;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WINDOWPLACEMENT {
    pub length: u32,
    pub flags: WINDOWPLACEMENT_FLAGS,
    pub showCmd: u32,
    pub ptMinPosition: super::super::Foundation::POINT,
    pub ptMaxPosition: super::super::Foundation::POINT,
    pub rcNormalPosition: super::super::Foundation::RECT,
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WINDOWPLACEMENT_FLAGS(pub u32);
windows_core::flags!(WINDOWPLACEMENT_FLAGS);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WINDOW_EX_STYLE(pub u32);
windows_core::flags!(WINDOW_EX_STYLE);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WINDOW_LONG_PTR_INDEX(pub i32);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WINDOW_STYLE(pub u32);
windows_core::flags!(WINDOW_STYLE);
pub const WM_APP: u32 = 32768;
pub const WM_CAPTURECHANGED: u32 = 533;
pub const WM_CHAR: u32 = 258;
pub const WM_CLOSE: u32 = 16;
pub const WM_DISPLAYCHANGE: u32 = 126;
pub const WM_DPICHANGED: u32 = 736;
pub const WM_ERASEBKGND: u32 = 20;
pub const WM_INPUT: u32 = 255;
pub const WM_KEYDOWN: u32 = 256;
pub const WM_KEYUP: u32 = 257;
pub const WM_KILLFOCUS: u32 = 8;
pub const WM_LBUTTONDOWN: u32 = 513;
pub const WM_LBUTTONUP: u32 = 514;
pub const WM_MBUTTONDOWN: u32 = 519;
pub const WM_MBUTTONUP: u32 = 520;
pub const WM_MOUSEMOVE: u32 = 512;
pub const WM_MOUSEWHEEL: u32 = 522;
pub const WM_NCCREATE: u32 = 129;
pub const WM_NCDESTROY: u32 = 130;
pub const WM_NULL: u32 = 0;
pub const WM_PAINT: u32 = 15;
pub const WM_RBUTTONDOWN: u32 = 516;
pub const WM_RBUTTONUP: u32 = 517;
pub const WM_SETCURSOR: u32 = 32;
pub const WM_SETFOCUS: u32 = 7;
pub const WM_SIZE: u32 = 5;
pub const WM_SYSCOMMAND: u32 = 274;
pub const WM_SYSKEYDOWN: u32 = 260;
pub const WM_SYSKEYUP: u32 = 261;
pub const WM_WINDOWPOSCHANGED: u32 = 71;
pub const WM_XBUTTONDOWN: u32 = 523;
pub const WM_XBUTTONUP: u32 = 524;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: WNDCLASS_STYLES,
    pub lpfnWndProc: WNDPROC,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: super::super::Foundation::HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: super::super::Graphics::Gdi::HBRUSH,
    pub lpszMenuName: windows_core::PCWSTR,
    pub lpszClassName: windows_core::PCWSTR,
    pub hIconSm: HICON,
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WNDCLASS_STYLES(pub u32);
windows_core::flags!(WNDCLASS_STYLES);
pub type WNDPROC = Option<unsafe extern "system" fn(param0: super::super::Foundation::HWND, param1: u32, param2: super::super::Foundation::WPARAM, param3: super::super::Foundation::LPARAM) -> super::super::Foundation::LRESULT>;
pub const WS_EX_LAYERED: WINDOW_EX_STYLE = WINDOW_EX_STYLE(524288);
pub const WS_EX_NOACTIVATE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(134217728);
pub const WS_EX_TOOLWINDOW: WINDOW_EX_STYLE = WINDOW_EX_STYLE(128);
pub const WS_EX_TRANSPARENT: WINDOW_EX_STYLE = WINDOW_EX_STYLE(32);
pub const WS_OVERLAPPEDWINDOW: WINDOW_STYLE = WINDOW_STYLE(13565952);
pub const XBUTTON1: u16 = 1;
