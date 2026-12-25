use ke_formats::Game;

/// Something that differs between the games: the number of a text, a color, the name of a picture. K1's comes first and K2's
/// second.
///
/// Whoever takes one also takes a single value, which then holds for both games.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Both<T>(pub T, pub T);

impl<T> Both<T> {
    /// The one that belongs to a game.
    pub fn of(self, game: Game) -> T {
        match game {
            Game::K1 => self.0,
            Game::K2 => self.1,
        }
    }
}

impl<T: Copy> From<T> for Both<T> {
    fn from(value: T) -> Self {
        Self(value, value)
    }
}
