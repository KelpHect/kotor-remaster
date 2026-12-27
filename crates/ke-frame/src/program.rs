use std::collections::BTreeSet;

use ke_formats::Game;

use crate::{FigureView, Settings};

/// What the screens outside of a running game show, such as the main menu, the options and the list of saves.
///
/// The program fills it, not the game: there may be no game at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgramView {
    /// What it is doing.
    pub activity: Activity,
    /// What the player has set.
    pub settings: Settings,
    /// The saved games in the order of their folders' names (K1 0x006cc160).
    pub saves: Vec<SaveView>,
    /// The movies of the game that are there, by their names in lower case.
    pub movies: Vec<String>,
    /// Those of them that the player has seen while playing.
    pub seen_movies: BTreeSet<String>,
    /// Whether there is what it takes to draw the look of the Remaster.
    pub has_remaster: bool,
    /// The sizes the window can have.
    pub window_sizes: Vec<[u32; 2]>,
    /// What is being loaded, while something is.
    pub loading: Option<LoadingView>,
    /// The movie that covers the display, while there is one.
    pub movie: Option<MovieView>,
    /// Who is in the scene behind the main menu of K2.
    pub title: TitleView,
    /// Which pieces of music the player of K2 knows: a bit for each number in the column `unlockplanet` of
    /// `musictable.2da`. The first digit in the name of a module says which one the way there adds (K2 0x0079fc40).
    pub known_music: u16,
    /// The number of the last piece that a screen has played and that came to its end.
    pub ended_music: Option<u32>,
}

/// The scene behind the main menu of K2, as the last game of the player left it (K2 0x007b5f50).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleView {
    /// The value of the script variable `GBL_MAIN_SITH_LORD`: from 0 to 3 for somebody of the story, 4 for the player.
    pub lord: u8,
    /// What the player's character looked like.
    pub hero: Option<FigureView>,
}

/// What the program is doing. Movies and the loading screen lie over that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    /// It looks for the installed games and reads what it always needs of one. There is nothing to show yet.
    #[default]
    Starting,
    /// Both games are there, and the player says which one to play.
    Choosing,
    /// The main menu is open.
    Menu,
    /// The player makes a character for a new game.
    Creating,
    /// A game runs, which loading another one would end.
    Playing,
}

/// A movie that covers the display.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovieView {
    /// Its name in lower case.
    pub name: String,
    /// Another one each time that a movie begins, also when it is the same movie again.
    pub number: u32,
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
    /// Whether the original played with the files of mods then. K2 marks such saves.
    pub is_modded: bool,
    /// The name of the player's character. K2 lists the saves of one character at a time.
    pub hero: String,
    /// When it was saved, by the clock on the player's wall: the seconds since 1970 began there.
    pub saved: u64,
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
    /// Save the running game in the place for quick saves.
    QuickSave,
    /// Go on with the quick save.
    QuickLoad,
    /// Leave the running game for the main menu.
    ToMainMenu,
    /// Show a movie of the game.
    PlayMovie {
        /// Its name.
        name: String,
    },
    /// The movie is over, or the player has seen enough of it.
    EndMovie {
        /// The number of its view.
        number: u32,
    },
    /// Play this one of the two installed games.
    ChooseGame(Game),
    /// Use these settings from now on, and keep them.
    ChangeSettings(Box<Settings>),
    /// Close the program.
    Quit,
}
