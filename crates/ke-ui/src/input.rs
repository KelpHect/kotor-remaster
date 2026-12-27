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
    /// The right mouse button went down.
    RightButtonDown,
    /// The right mouse button came up.
    RightButtonUp,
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
    /// A button of a game controller went down, or its stick was pushed that far. It comes again while it is held.
    PadDown {
        /// Which one.
        button: PadButton,
        /// Whether it was down already.
        is_repeat: bool,
    },
    /// The game controller has been unplugged.
    PadGone,
    /// A stick of the controller is pushed, which steers somebody and is no button.
    PadSteers,
}

/// A button of a game controller. The original still answers to those of the console (such as K1 0x0041c4a0's events 39 to
/// 64).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum PadButton {
    A,
    B,
    X,
    Y,
    Start,
    Back,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    /// The left stick, pressed.
    LeftStick,
    /// The right stick, pressed.
    RightStick,
    /// The directions of the cross and of the left stick.
    Up,
    Down,
    Left,
    Right,
    /// The right stick, for texts that are too long.
    ScrollUp,
    ScrollDown,
}
