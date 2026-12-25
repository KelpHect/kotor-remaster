use ke_math::Vec2;

/// Something the player did, as the window or a controller reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The pointer is over this pixel of the display.
    PointerMoved(Vec2),
    /// The pointer is somewhere else.
    PointerLeft,
    /// The left mouse button went down.
    ButtonDown,
    /// The left mouse button came up.
    ButtonUp,
    /// The wheel turned by so many notches; away from the player is positive.
    Wheel(f32),
    /// A key went down, or repeats because it is held. The number is its DirectInput scan code.
    KeyDown {
        /// The key.
        key: u8,
        /// Whether it was down already.
        is_repeat: bool,
    },
    /// A key came up.
    KeyUp(u8),
    /// The player typed a letter.
    Letter(char),
}

/// Keys that mean the same in every screen.
pub(crate) mod keys {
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
}
