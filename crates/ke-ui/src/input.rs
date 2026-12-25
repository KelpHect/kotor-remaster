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
