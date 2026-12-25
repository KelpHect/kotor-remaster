use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
use windows::core::HSTRING;

/// Tells the player about a failure and waits until the message is closed.
pub fn show_error(title: &str, text: &str) {
    // SAFETY: both strings are terminated and live for the call. Without a desktop the call fails, and nobody would see
    // the message anyway.
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}
