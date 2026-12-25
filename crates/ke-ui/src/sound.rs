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
    /// The leader does what it was told.
    pub const ACTION: Self = Self(6);
    /// A slot went to another action.
    pub const ACTION_TURN: Self = Self(7);
    /// Somebody put something on.
    pub const EQUIP: Self = Self(10);
    /// Somebody took something off.
    pub const DROP: Self = Self(11);
    /// Somebody can choose what it learns on its next level.
    pub const LEVEL_UP: Self = Self(12);
    /// The party got something, or there is a new entry in the journal.
    pub const GAIN: Self = Self(13);
    /// A quest is over.
    pub const QUEST_DONE: Self = Self(14);
    /// The game asks something.
    pub const PROMPT: Self = Self(15);
    /// An item got its upgrades.
    pub const UPGRADE: Self = Self(16);
}
