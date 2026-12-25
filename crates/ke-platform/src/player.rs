//! What a player and Windows do to a window, for tests of programs that have one.

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::WindowHandle;

/// Each call returns when the window's thread has handled it.
impl WindowHandle {
    /// Drags the edges until the window has this size in pixels, frame included.
    pub fn drag_to(self, size: [u32; 2]) {
        let keep = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: plain values; a stale window makes the call fail.
        let _ = unsafe { SetWindowPos(self.window(), None, 0, 0, size[0] as i32, size[1] as i32, keep) };
    }

    /// Minimises the window as far as the program can tell. A hidden one would appear on the task bar otherwise.
    pub fn minimise(self) {
        self.send(WM_SIZE, SIZE_MINIMIZED as usize, 0);
    }

    /// Undoes [`minimise`](Self::minimise).
    pub fn restore(self) {
        let mut picture = RECT::default();
        // SAFETY: `picture` is valid for the call.
        let _ = unsafe { GetClientRect(self.window(), &mut picture) };
        self.send(WM_SIZE, SIZE_RESTORED as usize, (picture.right | picture.bottom << 16) as isize);
    }

    /// Moves the window to a display with another scale, given in per cent.
    pub fn change_scale(self, percent: u32) {
        let mut place = RECT::default();
        // SAFETY: `place` is valid for the call.
        let before = unsafe {
            let _ = GetWindowRect(self.window(), &mut place);
            GetDpiForWindow(self.window())
        };
        let after = 96 * percent / 100;
        let scaled = |side: i32| side * after as i32 / before.max(1) as i32;
        place.right = place.left + scaled(place.right - place.left);
        place.bottom = place.top + scaled(place.bottom - place.top);
        self.send(WM_DPICHANGED, (after | after << 16) as usize, &raw const place as isize);
    }

    /// Presses Alt+Enter.
    pub fn press_alt_enter(self) {
        let (enter, alt) = (0x1C << 16, 1 << 29);
        self.send(WM_SYSKEYDOWN, VK_RETURN.0.into(), 1 | enter | alt);
        self.send(WM_SYSKEYUP, VK_RETURN.0.into(), 1 | enter | alt | 3 << 30);
    }

    /// Clicks the close button.
    pub fn click_close(self) {
        self.send(WM_CLOSE, 0, 0);
    }

    fn window(self) -> HWND {
        HWND(self.raw() as *mut _)
    }

    fn send(self, message: u32, wparam: usize, lparam: isize) {
        // SAFETY: a pointer among the arguments belongs to the caller, which waits for the answer.
        unsafe { SendMessageW(self.window(), message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) };
    }
}
