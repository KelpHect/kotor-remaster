use std::fmt;

use ke_reflect::Reflect;

/// Names an object of the game world, with the number that scripts use for it.
///
/// An id is never used twice in a campaign, so an old one finds nothing instead of the wrong object.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct ObjectId(u32);

impl ObjectId {
    /// The object that runs the script, as compiled scripts write it.
    pub const SELF: Self = Self(0);
    /// No object.
    pub const INVALID: Self = Self(0x7F00_0000);

    /// The object with this number.
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// The number scripts and saves use.
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// Whether this names an object at all. The object may be gone.
    pub const fn is_valid(self) -> bool {
        self.0 != Self::INVALID.0
    }
}

impl Default for ObjectId {
    fn default() -> Self {
        Self::INVALID
    }
}

impl fmt::Debug for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_valid() { write!(f, "#{:x}", self.0) } else { f.write_str("no object") }
    }
}
