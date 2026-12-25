/// What the screens outside of a running game show, such as the main menu.
///
/// The program fills it, not the game: there may be no game at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgramView {}

/// Something a screen wants the program to do. Unlike a [`Command`](crate::Command) it isn't part of a recording.
#[derive(Clone, Debug, PartialEq)]
pub enum ProgramCommand {
    /// Start a new game with the choice of a character.
    NewGame,
    /// Close the program.
    Quit,
}
