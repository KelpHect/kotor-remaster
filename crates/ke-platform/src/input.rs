use windows::Win32::UI::Input::KeyboardAndMouse::{
    MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, VK_DELETE, VK_DOWN, VK_INSERT, VK_PRIOR,
};
use windows::Win32::UI::Input::{MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, RAWMOUSE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
};

/// A key by its place on the keyboard, whatever the layout prints on it.
///
/// The number is the key's scan code, plus 0x80 for the keys that came with later keyboards. DirectInput, which the
/// original games use, numbers keys the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u8);

impl Key {
    /// Enter in the main block.
    pub const ENTER: Self = Self(0x1C);
    /// Enter on the number pad.
    pub const PAD_ENTER: Self = Self(0x9C);

    /// The key of a keyboard message. `None` for the Shift presses that Windows makes up around the arrow keys.
    pub(crate) fn of_message(virtual_key: u32, details: u32) -> Option<Self> {
        let (mut code, mut late) = ((details >> 16) as u8, details & 1 << 24 != 0);
        if code == 0 {
            // Made by a program, such as an on-screen keyboard, that only named the key's meaning.
            // SAFETY: plain values.
            let full = unsafe { MapVirtualKeyW(virtual_key, MAPVK_VK_TO_VSC_EX) };
            // Windows answers with the number pad's keys for the arrows and the keys above them.
            let has_twin = (VK_PRIOR.0..=VK_DOWN.0).contains(&(virtual_key as u16))
                || [VK_INSERT.0, VK_DELETE.0].contains(&(virtual_key as u16));
            (code, late) = (full as u8, full > 0xFF || has_twin);
        }
        match (code & 0x7F, late) {
            (0, _) | (0x2A, true) => None,
            // Programs that press the right Shift key for the player give it a mark that the real one doesn't have.
            (0x36, _) => Some(Self(0x36)),
            // In window messages Pause and Num Lock carry each other's mark.
            (0x45, late) => Some(Self(if late { 0x45 } else { 0xC5 })),
            (code, late) => Some(Self(if late { code | 0x80 } else { code })),
        }
    }
}

/// A button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Under the index finger of a right-handed player.
    Left,
    /// The one beside it.
    Right,
    /// The wheel, pressed.
    Middle,
    /// The rear thumb button.
    Back,
    /// The front thumb button.
    Forward,
}

/// Turns raw mouse reports into movement.
///
/// A mouse reports movement. Remote desktops, virtual machines and pen tablets report places, and the movement is the
/// way from one to the next.
#[derive(Default)]
pub(crate) struct MouseTracker {
    last_place: Option<[i32; 2]>,
}

impl MouseTracker {
    /// The movement of one report. `None` when it has none, such as a report about a button.
    pub(crate) fn movement(&mut self, report: &RAWMOUSE) -> Option<[i32; 2]> {
        let flags = report.usFlags.0;
        let movement = if flags & MOUSE_MOVE_ABSOLUTE.0 == 0 {
            [report.lLastX, report.lLastY]
        } else {
            let (width, height) = if flags & MOUSE_VIRTUAL_DESKTOP.0 == 0 {
                (SM_CXSCREEN, SM_CYSCREEN)
            } else {
                (SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
            };
            // SAFETY: plain values.
            let size = unsafe { [GetSystemMetrics(width), GetSystemMetrics(height)] };
            // Places are given in 65536ths of the desktop.
            let pixels = |place: i32, size: i32| (i64::from(place) * i64::from(size) / 65536) as i32;
            let place = [pixels(report.lLastX, size[0]), pixels(report.lLastY, size[1])];
            let last = self.last_place.replace(place).unwrap_or(place);
            [place[0] - last[0], place[1] - last[1]]
        };
        (movement != [0, 0]).then_some(movement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The second word of a key message for a scan code.
    fn details(code: u32, late: bool) -> u32 {
        1 | code << 16 | u32::from(late) << 24
    }

    #[test]
    fn keys_have_directinput_numbers() {
        assert_eq!(Key::of_message(0x57, details(0x11, false)), Some(Key(0x11)), "W");
        assert_eq!(Key::of_message(0x0D, details(0x1C, false)), Some(Key::ENTER));
        assert_eq!(Key::of_message(0x0D, details(0x1C, true)), Some(Key::PAD_ENTER));
        assert_eq!(
            Key::of_message(0x26, details(0x48, true)),
            Some(Key(0xC8)),
            "the up arrow, not 8 on the number pad"
        );
        assert_eq!(Key::of_message(0x13, details(0x45, false)), Some(Key(0xC5)), "Pause");
        assert_eq!(Key::of_message(0x90, details(0x45, true)), Some(Key(0x45)), "Num Lock");
    }

    #[test]
    fn made_up_shift_presses_are_dropped() {
        assert_eq!(Key::of_message(0x10, details(0x2A, true)), None);
        assert_eq!(Key::of_message(0x10, details(0x2A, false)), Some(Key(0x2A)), "the real left Shift");
    }

    #[test]
    fn a_key_without_a_scan_code_is_found_by_its_meaning() {
        assert_eq!(Key::of_message(0x0D, 1), Some(Key::ENTER));
        assert_eq!(Key::of_message(0x26, 1), Some(Key(0xC8)), "the up arrow");
    }

    fn report(flags: u16, x: i32, y: i32) -> RAWMOUSE {
        let mut report = RAWMOUSE { lLastX: x, lLastY: y, ..Default::default() };
        report.usFlags.0 = flags;
        report
    }

    #[test]
    fn a_mouse_reports_movement() {
        let mut mouse = MouseTracker::default();
        assert_eq!(mouse.movement(&report(0, 3, -4)), Some([3, -4]));
        assert_eq!(mouse.movement(&report(0, 0, 0)), None);
    }

    #[test]
    fn places_become_movement_after_the_first() {
        let mut mouse = MouseTracker::default();
        let place = MOUSE_MOVE_ABSOLUTE.0;
        assert_eq!(mouse.movement(&report(place, 32768, 32768)), None, "nothing to compare the first place with");
        let moved = mouse.movement(&report(place, 0, 32768)).expect("half a display to the left");
        assert!(moved[0] < 0 && moved[1] == 0, "{moved:?}");
        assert_eq!(mouse.movement(&report(place, 0, 32768)), None);
    }
}
