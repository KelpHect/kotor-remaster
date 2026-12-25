use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::error::Context;
use crate::input::MouseTracker;
use crate::{Error, Key, MouseButton, Result};

const CLASS: PCWSTR = w!("ke-window");

/// Pixels per inch at a display scale of 100 %.
const PLAIN_DPI: u32 = 96;

/// Requests of [`WindowHandle`], as messages.
const SHOW: u32 = WM_APP;
const CLOSE: u32 = WM_APP + 1;

/// A window to open.
#[derive(Clone, Debug)]
pub struct WindowDesc<'a> {
    /// Text of the title bar.
    pub title: &'a str,
    /// Size of the picture in 96ths of an inch: 800 are 1200 pixels on a display with a scale of 150 %. A window that
    /// doesn't fit the display becomes smaller.
    pub size: [u32; 2],
    /// Cover the whole display. The size is that of the window after Alt+Enter.
    pub full_screen: bool,
}

/// What happened to a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The picture has this many pixels now, and none while the window is minimised.
    Resized([u32; 2]),
    /// A 96th of an inch has this many pixels now: the window came to another display, or its setting changed.
    Rescaled(f32),
    /// The keyboard belongs to this window now, or no longer does.
    Focused(bool),
    /// A key went down.
    KeyDown(Key),
    /// A key is held down and repeats, as it does for typing.
    KeyRepeat(Key),
    /// A key came up, or the window lost the keyboard while it was down.
    KeyUp(Key),
    /// A mouse button went down over the picture.
    ButtonDown(MouseButton),
    /// A mouse button came up, or another window took the mouse while it was down.
    ButtonUp(MouseButton),
    /// The wheel turned by this many notches; away from the player is positive.
    Wheel(f32),
    /// The pointer is over this pixel, counted from the top left corner of the picture.
    PointerMoved([i32; 2]),
    /// The mouse moved by this much in its own unit, wherever the pointer is. Right and towards the player are positive.
    MouseMoved([i32; 2]),
    /// The player wants the window closed. It stays open until [`WindowHandle::close`].
    CloseRequested,
}

/// A window whose picture another thread draws.
///
/// It is made hidden, on the thread that then handles its messages with [`run`](Self::run). Alt+Enter switches between the
/// window and the whole display.
pub struct Window {
    hwnd: HWND,
    state: Rc<State>,
}

/// A way to a [`Window`] for every thread.
///
/// A request returns at once, and the window's thread carries it out. When the window is gone nothing happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowHandle(isize);

impl WindowHandle {
    /// Shows the window and brings it to the front.
    pub fn show(self) {
        self.post(SHOW);
    }

    /// Closes the window, which ends [`Window::run`]. Whatever draws into it must have let go of it before.
    pub fn close(self) {
        self.post(CLOSE);
    }

    /// The number Windows knows the window by.
    pub fn raw(self) -> isize {
        self.0
    }

    fn post(self, request: u32) {
        // SAFETY: plain values; an old handle makes the call fail, which is the documented behaviour.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), request, WPARAM(0), LPARAM(0)) };
    }
}

impl Window {
    /// Opens a hidden window. Every event goes to `sink` at once, on this thread, so `sink` must not wait for anything.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses the window, for example in a session without a desktop.
    pub fn open(desc: &WindowDesc<'_>, sink: impl FnMut(Event) + 'static) -> Result<Self> {
        // The picture is in real pixels on every display. Failing means that the program's manifest has already said so.
        // SAFETY: plain value.
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        register_class()?;
        let state = Rc::new(State::new(sink));
        let title: Vec<u16> = desc.title.encode_utf16().chain([0]).collect();
        // SAFETY: class and title are terminated and live for the call. The window keeps the pointer to `state` until it is
        // destroyed, and `Self` destroys it before it lets go of `state`.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Some(GetModuleHandleW(None).during("GetModuleHandleW")?.into()),
                Some(Rc::as_ptr(&state).cast()),
            )
        }
        .during("CreateWindowExW")?;
        let window = Self { hwnd, state };
        window.place(desc.size)?;
        if desc.full_screen {
            window.state.toggle_full_screen(hwnd);
        }
        window.listen_to_mouse()?;
        Ok(window)
    }

    /// A way to this window for other threads.
    pub fn handle(&self) -> WindowHandle {
        WindowHandle(self.hwnd.0 as isize)
    }

    /// Handles the window's messages until it is closed.
    pub fn run(self) {
        let mut message = MSG::default();
        // SAFETY: `message` is valid for each call.
        while !self.state.gone.get() && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            // SAFETY: the message was just filled in.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Gives the picture its size and puts the window in the middle of its display.
    fn place(&self, size: [u32; 2]) -> Result<()> {
        let room = display_of(self.hwnd).rcWork;
        // SAFETY: a live window.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        let pixels = size.map(|side| (side * dpi / PLAIN_DPI) as i32);
        let mut frame = RECT { left: 0, top: 0, right: pixels[0], bottom: pixels[1] };
        // SAFETY: `frame` is valid for the call.
        unsafe { AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi) }
            .during("AdjustWindowRectExForDpi")?;
        let width = width(&frame).min(width(&room));
        let height = height(&frame).min(height(&room));
        let left = (room.left + room.right - width) / 2;
        let top = (room.top + room.bottom - height) / 2;
        // SAFETY: a live window and plain values.
        unsafe { SetWindowPos(self.hwnd, None, left, top, width, height, SWP_NOZORDER | SWP_NOACTIVATE) }
            .during("SetWindowPos")
    }

    /// Asks for the movement of the mouse itself, which goes on when the pointer has reached the edge of the display.
    fn listen_to_mouse(&self) -> Result<()> {
        // Generic desktop page, mouse.
        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, hwndTarget: self.hwnd, ..Default::default() };
        // SAFETY: the slice is valid for the call, and the size is that of its element.
        unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) }
            .during("RegisterRawInputDevices")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if !self.state.gone.get() {
            // SAFETY: the window belongs to this thread, because `Window` can't leave it. `state` lives until this returns.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

/// What the window's procedure keeps between messages. Windows calls the procedure again while it is running, so every
/// part is borrowed for moments only.
struct State {
    sink: RefCell<Box<dyn FnMut(Event)>>,
    /// Events that came while the sink was busy.
    waiting: RefCell<VecDeque<Event>>,
    /// Keys that are down, one bit each.
    keys: Cell<[u128; 2]>,
    /// Mouse buttons that are down.
    buttons: RefCell<Vec<MouseButton>>,
    mouse: RefCell<MouseTracker>,
    pointer: Cell<Option<[i32; 2]>>,
    size: Cell<[u32; 2]>,
    /// Where the window goes when it stops covering the whole display. `None` while it is a normal window.
    windowed: Cell<Option<WINDOWPLACEMENT>>,
    /// The window is being moved over the whole display.
    covering: Cell<bool>,
    gone: Cell<bool>,
}

impl State {
    fn new(sink: impl FnMut(Event) + 'static) -> Self {
        Self {
            sink: RefCell::new(Box::new(sink)),
            waiting: RefCell::default(),
            keys: Cell::default(),
            buttons: RefCell::default(),
            mouse: RefCell::default(),
            pointer: Cell::default(),
            size: Cell::default(),
            windowed: Cell::default(),
            covering: Cell::default(),
            gone: Cell::default(),
        }
    }

    fn emit(&self, event: Event) {
        self.waiting.borrow_mut().push_back(event);
        // Busy when the sink made Windows send a message. The call that is running then delivers this event too.
        let Ok(mut sink) = self.sink.try_borrow_mut() else { return };
        loop {
            let Some(next) = self.waiting.borrow_mut().pop_front() else { return };
            sink(next);
        }
    }

    /// Handles a message. `None` leaves it to Windows.
    fn handle(&self, hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        match message {
            WM_SIZE => {
                let minimised = wparam.0 == SIZE_MINIMIZED as usize;
                let size = if minimised { [0, 0] } else { [low(lparam.0).into(), high(lparam.0).into()] };
                if self.size.replace(size) != size {
                    self.emit(Event::Resized(size));
                }
                DONE
            }
            WM_DPICHANGED => {
                self.emit(Event::Rescaled(f32::from(low(wparam.0 as isize)) / PLAIN_DPI as f32));
                if self.windowed.get().is_some() {
                    self.cover_display(hwnd);
                } else {
                    // SAFETY: Windows passes the place it suggests, valid for the message.
                    let place = unsafe { *(lparam.0 as *const RECT) };
                    move_window(hwnd, &place, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                DONE
            }
            // The display changed its resolution, or Windows moved the window to another one.
            WM_DISPLAYCHANGE | WM_WINDOWPOSCHANGED => {
                if self.windowed.get().is_some() {
                    self.cover_display(hwnd);
                }
                None
            }
            WM_CLOSE => {
                self.emit(Event::CloseRequested);
                DONE
            }
            WM_SETFOCUS => {
                self.emit(Event::Focused(true));
                DONE
            }
            WM_KILLFOCUS => {
                self.release_keys();
                self.emit(Event::Focused(false));
                DONE
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => self.key_down(hwnd, message, wparam, lparam),
            WM_KEYUP | WM_SYSKEYUP => {
                if let Some(key) = Key::of_message(wparam.0 as u32, lparam.0 as u32).filter(|key| self.is_down(*key)) {
                    self.mark(key, false);
                    self.emit(Event::KeyUp(key));
                }
                (message == WM_KEYUP).then_some(LRESULT(0))
            }
            // Alt alone, or with a letter, would open the window's menu and stop the keyboard. Alt+Space may.
            WM_SYSCOMMAND if wparam.0 as u32 & 0xFFF0 == SC_KEYMENU && lparam.0 != ' ' as isize => DONE,
            WM_LBUTTONDOWN => self.button_down(hwnd, MouseButton::Left),
            WM_LBUTTONUP => self.button_up(MouseButton::Left),
            WM_RBUTTONDOWN => self.button_down(hwnd, MouseButton::Right),
            WM_RBUTTONUP => self.button_up(MouseButton::Right),
            WM_MBUTTONDOWN => self.button_down(hwnd, MouseButton::Middle),
            WM_MBUTTONUP => self.button_up(MouseButton::Middle),
            WM_XBUTTONDOWN => self.button_down(hwnd, thumb_button(wparam)),
            WM_XBUTTONUP => self.button_up(thumb_button(wparam)),
            WM_CAPTURECHANGED => {
                for button in self.buttons.take() {
                    self.emit(Event::ButtonUp(button));
                }
                DONE
            }
            WM_MOUSEWHEEL => {
                let turned = high(wparam.0 as isize) as i16;
                self.emit(Event::Wheel(f32::from(turned) / WHEEL_DELTA as f32));
                DONE
            }
            WM_MOUSEMOVE => {
                let place = [i32::from(low(lparam.0) as i16), i32::from(high(lparam.0) as i16)];
                // Windows repeats the message when anything on the display changes.
                if self.pointer.replace(Some(place)) != Some(place) {
                    self.emit(Event::PointerMoved(place));
                }
                DONE
            }
            WM_INPUT => {
                let movement = raw_input(HRAWINPUT(lparam.0 as *mut _))
                    .filter(|input| input.header.dwType == RIM_TYPEMOUSE.0)
                    // SAFETY: the type says that this is a report of a mouse.
                    .and_then(|input| self.mouse.borrow_mut().movement(unsafe { &input.data.mouse }));
                if let Some(movement) = movement {
                    self.emit(Event::MouseMoved(movement));
                }
                // Windows frees the report.
                None
            }
            // The picture covers everything, so there is no background to paint.
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                // SAFETY: a live window.
                let _ = unsafe { ValidateRect(Some(hwnd), None) };
                DONE
            }
            SHOW => {
                // SAFETY: a live window. Windows may refuse to bring it to the front, which is its right.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(hwnd);
                }
                DONE
            }
            CLOSE => {
                // SAFETY: a live window of this thread.
                let _ = unsafe { DestroyWindow(hwnd) };
                DONE
            }
            _ => None,
        }
    }

    fn key_down(&self, hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let with_alt = message == WM_SYSKEYDOWN;
        let key = Key::of_message(wparam.0 as u32, lparam.0 as u32);
        let was_down = lparam.0 & 1 << 30 != 0;
        if with_alt && matches!(key, Some(Key::ENTER | Key::PAD_ENTER)) {
            if !was_down {
                self.toggle_full_screen(hwnd);
            }
            return Some(LRESULT(0));
        }
        if let Some(key) = key {
            let repeats = self.is_down(key);
            self.mark(key, true);
            self.emit(if repeats { Event::KeyRepeat(key) } else { Event::KeyDown(key) });
        }
        // Windows acts on combinations with Alt, such as Alt+F4.
        (!with_alt).then_some(LRESULT(0))
    }

    fn is_down(&self, key: Key) -> bool {
        self.keys.get()[usize::from(key.0 >> 7)] >> (key.0 & 0x7F) & 1 != 0
    }

    fn mark(&self, key: Key, down: bool) {
        let mut keys = self.keys.get();
        let (half, bit) = (&mut keys[usize::from(key.0 >> 7)], 1 << (key.0 & 0x7F));
        if down {
            *half |= bit
        } else {
            *half &= !bit
        }
        self.keys.set(keys);
    }

    fn release_keys(&self) {
        for key in (0..=u8::MAX).map(Key).filter(|key| self.is_down(*key)) {
            self.mark(key, false);
            self.emit(Event::KeyUp(key));
        }
    }

    fn button_down(&self, hwnd: HWND, button: MouseButton) -> Option<LRESULT> {
        if !self.buttons.borrow().contains(&button) {
            self.buttons.borrow_mut().push(button);
            // The release then comes to this window even when the pointer has left it.
            // SAFETY: a live window of this thread.
            unsafe { SetCapture(hwnd) };
            self.emit(Event::ButtonDown(button));
        }
        Some(LRESULT(0))
    }

    fn button_up(&self, button: MouseButton) -> Option<LRESULT> {
        let held = self.buttons.borrow().iter().position(|other| *other == button);
        if let Some(held) = held {
            self.buttons.borrow_mut().remove(held);
            self.emit(Event::ButtonUp(button));
            if self.buttons.borrow().is_empty() {
                // SAFETY: a call without arguments.
                let _ = unsafe { ReleaseCapture() };
            }
        }
        Some(LRESULT(0))
    }

    fn toggle_full_screen(&self, hwnd: HWND) {
        // SAFETY: a live window; the structs are valid for the calls.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let frame = WS_OVERLAPPEDWINDOW.0 as isize;
            if let Some(mut placement) = self.windowed.take() {
                if !IsWindowVisible(hwnd).as_bool() {
                    // Going back would show it otherwise.
                    placement.showCmd = SW_HIDE.0 as u32;
                }
                SetWindowLongPtrW(hwnd, GWL_STYLE, style | frame);
                let _ = SetWindowPlacement(hwnd, &placement);
                let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
                move_window(hwnd, &RECT::default(), same | SWP_FRAMECHANGED);
            } else {
                let mut placement =
                    WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut placement);
                self.windowed.set(Some(placement));
                SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
                self.cover_display(hwnd);
            }
        }
    }

    /// Puts the window exactly over the display it is on. The picture then goes to the display directly, without a copy
    /// through the desktop.
    fn cover_display(&self, hwnd: HWND) {
        // SAFETY: a live window.
        if unsafe { IsIconic(hwnd) }.as_bool() || self.covering.get() {
            return;
        }
        let display = display_of(hwnd).rcMonitor;
        let mut place = RECT::default();
        // SAFETY: as above, and `place` is valid for the call.
        let known = unsafe { GetWindowRect(hwnd, &mut place) }.is_ok();
        if !known || place != display {
            self.covering.set(true);
            move_window(hwnd, &display, SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            self.covering.set(false);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes a live window. Its user data is null or the `State` that `Window::open` handed over, which
    // lives until the window is destroyed. The last message takes the pointer away.
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if let Some(state) = state.as_ref() {
            if message == WM_NCDESTROY {
                state.gone.set(true);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                // Wakes `Window::run` in case it is waiting for a message.
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
            } else if let Some(result) = state.handle(hwnd, message, wparam, lparam) {
                return result;
            }
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

/// Tells Windows once which procedure the windows of this program have.
fn register_class() -> Result<()> {
    static REGISTERED: OnceLock<Result<()>> = OnceLock::new();
    let register = || {
        // SAFETY: the class name and the procedure live as long as the program.
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None).during("GetModuleHandleW")?.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).during("LoadCursorW")?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(Error { call: "RegisterClassExW", source: windows::core::Error::from_thread() });
            }
        }
        Ok(())
    };
    REGISTERED.get_or_init(register).clone()
}

fn display_of(hwnd: HWND) -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the nearest display always exists, and `info` has its size filled in.
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    info
}

fn move_window(hwnd: HWND, place: &RECT, flags: SET_WINDOW_POS_FLAGS) {
    // Failing leaves the window where it is, and nothing better can be done.
    // SAFETY: plain values; a stale window makes the call fail.
    let _ = unsafe { SetWindowPos(hwnd, None, place.left, place.top, width(place), height(place), flags) };
}

fn raw_input(handle: HRAWINPUT) -> Option<RAWINPUT> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: the target has the size that is passed along; a report that doesn't fit is refused.
    let read = unsafe {
        GetRawInputData(handle, RID_INPUT, Some((&raw mut input).cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32)
    };
    (read != u32::MAX && read != 0).then_some(input)
}

fn thumb_button(wparam: WPARAM) -> MouseButton {
    if high(wparam.0 as isize) == XBUTTON1 { MouseButton::Back } else { MouseButton::Forward }
}

fn low(word: isize) -> u16 {
    word as u16
}

fn high(word: isize) -> u16 {
    (word >> 16) as u16
}

fn width(rect: &RECT) -> i32 {
    rect.right - rect.left
}

fn height(rect: &RECT) -> i32 {
    rect.bottom - rect.top
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;

    type Log = Rc<RefCell<Vec<Event>>>;

    /// A window that stays hidden, and what happens to it from now on.
    fn open() -> (Window, Log) {
        let log = Log::default();
        let sink = Rc::clone(&log);
        let desc = WindowDesc { title: "test", size: [640, 360], full_screen: false };
        let window = Window::open(&desc, move |event| {
            sink.borrow_mut().push(event);
        })
        .expect("a window");
        (window, log)
    }

    fn send(window: &Window, message: u32, wparam: usize, lparam: isize) {
        // SAFETY: the test's own window; pointers among the arguments live until the call returns.
        unsafe { SendMessageW(window.hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) };
    }

    fn picture(window: &Window) -> [u32; 2] {
        let mut area = RECT::default();
        // SAFETY: a live window.
        unsafe { GetClientRect(window.hwnd, &mut area) }.expect("the picture's size");
        [width(&area) as u32, height(&area) as u32]
    }

    fn place(window: &Window) -> RECT {
        let mut place = RECT::default();
        // SAFETY: a live window.
        unsafe { GetWindowRect(window.hwnd, &mut place) }.expect("the window's place");
        place
    }

    /// The second word of a key message for a scan code.
    fn key(code: isize) -> isize {
        1 | code << 16
    }

    #[test]
    fn the_picture_has_the_asked_size_at_the_scale_of_its_display() {
        let (window, log) = open();
        // SAFETY: a live window.
        let dpi = unsafe { GetDpiForWindow(window.hwnd) };
        let expected = [640 * dpi / 96, 360 * dpi / 96];
        assert_eq!(picture(&window), expected);
        assert_eq!(log.borrow().last(), Some(&Event::Resized(expected)), "the last event tells the size");
        // SAFETY: a live window.
        assert!(!unsafe { IsWindowVisible(window.hwnd) }.as_bool());
    }

    #[test]
    fn a_minimised_window_has_no_picture() {
        let (window, log) = open();
        let size = picture(&window);
        log.borrow_mut().clear();
        send(&window, WM_SIZE, SIZE_MINIMIZED as usize, 0);
        send(&window, WM_SIZE, SIZE_RESTORED as usize, (size[0] | size[1] << 16) as isize);
        assert_eq!(*log.borrow(), [Event::Resized([0, 0]), Event::Resized(size)]);
    }

    #[test]
    fn a_display_with_another_scale_gets_the_place_windows_suggests() {
        let (window, log) = open();
        log.borrow_mut().clear();
        let suggested = RECT { left: 40, top: 30, right: 1040, bottom: 630 };
        send(&window, WM_DPICHANGED, 144 | 144 << 16, &raw const suggested as isize);
        assert_eq!(place(&window), suggested);
        assert_eq!(*log.borrow(), [Event::Rescaled(1.5), Event::Resized(picture(&window))]);
    }

    #[test]
    fn alt_enter_covers_the_display_and_comes_back() {
        let (window, log) = open();
        let (before, size) = (place(&window), picture(&window));
        log.borrow_mut().clear();
        let with_alt = 1 << 29;
        let press = || send(&window, WM_SYSKEYDOWN, VK_RETURN.0.into(), key(0x1C) | with_alt);

        press();
        let display = display_of(window.hwnd).rcMonitor;
        assert_eq!(place(&window), display);
        assert_eq!(picture(&window), [width(&display) as u32, height(&display) as u32], "nothing but picture");
        // Another program, or Windows itself, moves the window.
        move_window(window.hwnd, &RECT { left: 5, top: 5, right: 400, bottom: 300 }, SWP_NOZORDER | SWP_NOACTIVATE);
        assert_eq!(place(&window), display, "it goes on covering the display");
        send(&window, WM_SYSKEYDOWN, VK_RETURN.0.into(), key(0x1C) | with_alt | 1 << 30);
        assert_eq!(place(&window), display, "holding the keys doesn't switch back and forth");

        press();
        assert_eq!((place(&window), picture(&window)), (before, size));
        // SAFETY: a live window.
        assert!(!unsafe { IsWindowVisible(window.hwnd) }.as_bool(), "a hidden window stays hidden");
        let sizes_only = log.borrow().iter().all(|event| matches!(event, Event::Resized(_)));
        assert!(sizes_only, "the switch is not a key press for the game: {:?}", log.borrow());
        assert_eq!(log.borrow().last(), Some(&Event::Resized(size)));
    }

    /// A window that began over the whole display is a normal, visible one after Alt+Enter.
    #[test]
    fn a_full_screen_start_leads_back_to_a_window() {
        let desc = WindowDesc { title: "test", size: [640, 360], full_screen: true };
        let window = Window::open(&desc, |_| ()).expect("a window");
        let display = display_of(window.hwnd).rcMonitor;
        assert_eq!(place(&window), display);
        // Shown, but so that nobody sees or touches it.
        let ghost = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: a live window. A layered window stays invisible until it gets a picture.
        unsafe {
            SetWindowLongPtrW(window.hwnd, GWL_EXSTYLE, ghost.0 as isize);
            let _ = ShowWindow(window.hwnd, SW_SHOWNA);
        }
        send(&window, WM_SYSKEYDOWN, VK_RETURN.0.into(), key(0x1C) | 1 << 29);
        // SAFETY: a live window.
        assert!(unsafe { IsWindowVisible(window.hwnd) }.as_bool(), "the window has vanished");
        // SAFETY: a live window.
        let dpi = unsafe { GetDpiForWindow(window.hwnd) };
        assert_eq!(picture(&window), [640 * dpi / 96, 360 * dpi / 96]);
    }

    #[test]
    fn every_press_ends_with_a_release() {
        let (window, log) = open();
        log.borrow_mut().clear();
        let (w, up_arrow) = (Key(0x11), Key(0xC8));
        send(&window, WM_KEYDOWN, 0x57, key(0x11));
        send(&window, WM_KEYDOWN, 0x57, key(0x11) | 1 << 30);
        send(&window, WM_KEYDOWN, 0x26, key(0x48) | 1 << 24);
        send(&window, WM_KEYUP, 0x57, key(0x11) | 3 << 30);
        send(&window, WM_LBUTTONDOWN, 0, 0);
        send(&window, WM_KILLFOCUS, 0, 0);
        send(&window, WM_KEYUP, 0x26, key(0x48) | 1 << 24 | 3 << 30);
        send(&window, WM_LBUTTONUP, 0, 0);
        assert_eq!(
            *log.borrow(),
            [
                Event::KeyDown(w),
                Event::KeyRepeat(w),
                Event::KeyDown(up_arrow),
                Event::KeyUp(w),
                Event::ButtonDown(MouseButton::Left),
                Event::KeyUp(up_arrow),
                Event::Focused(false),
                Event::ButtonUp(MouseButton::Left),
            ]
        );
    }

    #[test]
    fn pointer_and_wheel_have_signs() {
        let (window, log) = open();
        log.borrow_mut().clear();
        let left_of_the_picture = (20 << 16) | 0xFFF6;
        send(&window, WM_MOUSEMOVE, 0, left_of_the_picture);
        send(&window, WM_MOUSEMOVE, 0, left_of_the_picture);
        send(&window, WM_MOUSEWHEEL, 0xFFC4 << 16, 0);
        assert_eq!(*log.borrow(), [Event::PointerMoved([-10, 20]), Event::Wheel(-0.5)]);
    }

    #[test]
    fn the_window_stays_until_another_thread_closes_it() {
        let (window, log) = open();
        send(&window, WM_CLOSE, 0, 0);
        assert_eq!(log.borrow().last(), Some(&Event::CloseRequested));
        let handle = window.handle();
        std::thread::spawn(move || handle.close());
        window.run();
        // SAFETY: any number may be asked for.
        assert!(!unsafe { IsWindow(Some(HWND(handle.raw() as *mut _))) }.as_bool());
        handle.close();
    }

    /// An event that arrives while the sink is running waits until it is done.
    #[test]
    fn the_sink_is_never_called_twice_at_once() {
        let (window, log) = open();
        log.borrow_mut().clear();
        let busy = window.state.sink.borrow_mut();
        window.state.emit(Event::Wheel(1.0));
        window.state.emit(Event::Wheel(2.0));
        assert_eq!(*log.borrow(), []);
        drop(busy);
        window.state.emit(Event::Wheel(3.0));
        assert_eq!(*log.borrow(), [Event::Wheel(1.0), Event::Wheel(2.0), Event::Wheel(3.0)]);
    }
}
