use ke_reflect::Reflect;

/// Words for the player.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum Words {
    /// A text of the game, by its number in the talk table.
    Number(u32),
    /// Words of their own, such as the name that the player gave.
    Own(String),
}

impl Default for Words {
    fn default() -> Self {
        Self::Own(String::new())
    }
}
