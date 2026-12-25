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
    /// The game asks something.
    pub const PROMPT: Self = Self(15);
}
