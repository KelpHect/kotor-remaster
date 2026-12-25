/// A sound of the interface, by its row in `guisounds.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sound(pub u8);

impl Sound {
    /// A button was pressed.
    pub const CLICK: Self = Self(0);
    /// Another control or row was lit.
    pub const ENTER: Self = Self(1);
    /// Something isn't possible.
    pub const ERROR: Self = Self(2);
    /// A toggle was switched.
    pub const CHECK: Self = Self(3);
    /// A screen that covers the whole display came up.
    pub const OPEN: Self = Self(4);
    /// It went away.
    pub const CLOSE: Self = Self(5);
    /// Somebody put something on.
    pub const EQUIP: Self = Self(10);
    /// Somebody took something off.
    pub const DROP: Self = Self(11);
    /// The game asks something.
    pub const PROMPT: Self = Self(15);
    /// An item got its upgrades.
    pub const UPGRADE: Self = Self(16);
}
