use std::collections::BTreeSet;

use crate::Settings;

/// What the screens outside of a running game show, such as the main menu, the options and the list of saves.
///
/// The program fills it, not the game: there may be no game at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgramView {
    /// What the player has set.
    pub settings: Settings,
    /// The saved games in the order of their folders' names (K1 0x006cc160).
    pub saves: Vec<SaveView>,
    /// The movies of the game that are there, by their names in lower case.
    pub movies: Vec<String>,
    /// Those of them that the player has seen while playing.
    pub seen_movies: BTreeSet<String>,
    /// The sizes the window can have.
    pub window_sizes: Vec<[u32; 2]>,
    /// Whether a game is running, which loading another one would end.
    pub is_playing: bool,
    /// What is being loaded, while something is.
    pub loading: Option<LoadingView>,
}

/// A saved game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveView {
    /// The name of its folder, which commands use for it.
    pub folder: String,
    /// The number at the start of the folder's name. The quick save has 0 and the automatic save 1.
    pub number: u32,
    /// The name the player gave it.
    pub name: String,
    /// Where it was saved: the planet and the place, with a hyphen between them.
    pub area: String,
    /// How long the game has been played, in seconds.
    pub played: u32,
    /// The pictures of the party, its leader first. Names the interface's source knows.
    pub portraits: Vec<String>,
    /// The picture of the moment, by a name the interface's source knows.
    pub picture: String,
    /// Whether the player used a cheat.
    pub has_cheated: bool,
}

/// What a loading screen shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadingView {
    /// The picture, such as `load_end_m01aa`. Without one the layout's own is shown.
    pub picture: Option<String>,
    /// The advice, by its place in the table of all texts. The games take the next one from the column `gameplayhint` or
    /// `storyhint` of `loadscreenhints.2da` each time, and save how far they are (K1 0x005f4760).
    pub hint: Option<u32>,
    /// How much is done, from 0 to 100.
    pub percent: u8,
}

/// Something a screen wants the program to do. Unlike a [`Command`](crate::Command) it isn't part of a recording.
#[derive(Clone, Debug, PartialEq)]
pub enum ProgramCommand {
    /// Start a new game with the choice of a character.
    NewGame,
    /// Go on with a saved game.
    Load {
        /// Its folder.
        folder: String,
    },
    /// Save the running game.
    Save {
        /// The folder of the save to replace. Without one it is a new save.
        folder: Option<String>,
        /// What the player calls it.
        name: String,
    },
    /// Delete a saved game.
    DeleteSave {
        /// Its folder.
        folder: String,
    },
    /// Show a movie of the game.
    PlayMovie {
        /// Its name.
        name: String,
    },
    /// Use these settings from now on, and keep them.
    ChangeSettings(Box<Settings>),
    /// Close the program.
    Quit,
}
