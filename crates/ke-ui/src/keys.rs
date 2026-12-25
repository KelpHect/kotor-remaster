//! Keys by their DirectInput scan codes, which are the same for every layout of a keyboard.

use ke_formats::TwoDa;
use ke_frame::KeySetting;

pub(crate) const ESCAPE: u8 = 0x01;
pub(crate) const BACKSPACE: u8 = 0x0E;
pub(crate) const TAB: u8 = 0x0F;
pub(crate) const ENTER: u8 = 0x1C;
pub(crate) const LEFT_SHIFT: u8 = 0x2A;
pub(crate) const RIGHT_SHIFT: u8 = 0x36;
pub(crate) const PAD_ENTER: u8 = 0x9C;
pub(crate) const UP: u8 = 0xC8;
pub(crate) const LEFT: u8 = 0xCB;
pub(crate) const RIGHT: u8 = 0xCD;
pub(crate) const DOWN: u8 = 0xD0;

/// The keys in the order of `bindablekeys.2da`.
#[rustfmt::skip]
const ROWS: [u8; 103] = [
    // Enter, the arrows, the number pad.
    0x1C, 0xCB, 0xCD, 0xC8, 0xD0, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49, 0x52, 0x53, 0x4A, 0x4E,
    // Shift, Alt, Control, Tab, Escape, and the keys above the arrows.
    0x2A, 0x36, 0x38, 0xB8, 0x1D, 0x9D, 0x0F, 0x01, 0xC7, 0xCF, 0xC9, 0xD1, 0xD2, 0xD3, 0xB7,
    // F1 to F12.
    0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    // A to Z.
    0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32,
    0x31, 0x18, 0x19, 0x10, 0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    // 1 to 9 and 0.
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
    // Space, Enter on the number pad, Caps Lock, Pause, F13 to F15.
    0x39, 0x9C, 0x3A, 0xC5, 0x64, 0x65, 0x66,
    // Punctuation, and the rest of the number pad.
    0x0C, 0x0D, 0x0E, 0x1A, 0x1B, 0x27, 0x28, 0x29, 0x2B, 0x33, 0x34, 0x35, 0x37, 0xB3, 0xB5,
];

/// How far the numbers of the original's events are from the rows of `keymap.2da` (K1 0x00621210).
pub(crate) const FIRST_EVENT: usize = 200;

/// How far the numbers of keys in `keymap.2da` are from the rows of `bindablekeys.2da` (K1 0x006eda80).
const FIRST: usize = 6;

/// The key that a cell of `keymap.2da` means.
pub fn of_keymap(number: i32) -> Option<u8> {
    ROWS.get(usize::try_from(number).ok()?.checked_sub(FIRST)?).copied()
}

/// The row of a key in `bindablekeys.2da`.
pub fn row(key: u8) -> Option<usize> {
    ROWS.iter().position(|other| *other == key)
}

/// Actions by their rows in `keymap.2da`: another leader, the first page of the menu, whose others follow in the order of
/// its bar, and the pages beside the one on show (K1 0x00621210, 0x00624970).
pub(crate) const CHANGE_LEADER: usize = 6;
/// While its key is down, whatever is under the pointer is explained at once (K1 0x005f4be0).
pub(crate) const HELP: usize = 25;
pub(crate) const FIRST_PAGE: usize = 9;
pub(crate) const PAGE_BEFORE: usize = 43;
pub(crate) const PAGE_AFTER: usize = 44;

/// Which key does what: `keymap.2da` with the changes of the player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyMap {
    /// By the row of the action.
    keys: Vec<Option<u8>>,
}

impl KeyMap {
    /// The map that a table and the changes of the player make.
    pub fn new(table: &TwoDa, changes: &[KeySetting]) -> Self {
        let number = |row, column| table.int(row, table.column(column));
        let usual = |row| of_keymap(number(row, "language0")?).filter(|_| number(row, "disabled") != Some(1));
        let mut keys: Vec<Option<u8>> = (0..table.rows()).map(usual).collect();
        for change in changes {
            if let Some(key) = keys.get_mut(change.action as usize) {
                *key = change.key;
            }
        }
        Self { keys }
    }

    /// The key for an action, by the row of the action in the table. The original adds 200 to it (K1 0x00621210).
    pub fn key(&self, action: usize) -> Option<u8> {
        self.keys.get(action).copied().flatten()
    }
}
