use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use ke_formats::{Game, Install, ReadError, ResRef, TalkTable};
use ke_frame::StepInput;
use ke_game::area::Destination;
use ke_game::module::OpenError;
use ke_game::save::LoadError;
use ke_game::{Content, Lengths, Output, World, module, step};

/// Where the content of modules comes from: an install, or a test that makes it up.
pub trait Library {
    /// The content for a module. The one without a name is the world before the first module, in which the player makes a
    /// character.
    ///
    /// # Errors
    ///
    /// Fails when there is no such module, or when its files can't be read.
    fn module(&mut self, name: ResRef) -> Result<&Content, PlayError>;
}

/// The files of an installed game, with those of one module in memory.
#[derive(Debug)]
pub struct Files {
    install: Install,
    texts: Arc<TalkTable>,
    /// How long recorded lines and movies are.
    lengths: Arc<Lengths>,
    /// The module whose files were needed last.
    last: Option<(ResRef, Arc<Content>)>,
}

/// A copy shares the opened archives and has no module in memory.
impl Clone for Files {
    fn clone(&self) -> Self {
        Self {
            install: self.install.clone(),
            texts: Arc::clone(&self.texts),
            lengths: Arc::clone(&self.lengths),
            last: None,
        }
    }
}

impl Files {
    /// Opens the game in a folder, which is only read.
    ///
    /// # Errors
    ///
    /// Fails when there is no game in it, or when a file that every module needs is missing or damaged.
    pub fn open(folder: impl Into<PathBuf>) -> Result<Self, PlayError> {
        let install = Install::open(folder)?;
        let texts = Arc::new(install.talk_table()?);
        let lengths = Arc::new(Lengths::read(install.resources())?);
        Ok(Self::of_open_game(install, texts, lengths))
    }

    /// The files of a game that is open already. Without the lengths of its recordings lines go by as if nobody spoke them, and
    /// movies are missing.
    pub fn of_open_game(install: Install, texts: Arc<TalkTable>, lengths: Arc<Lengths>) -> Self {
        Self { install, texts, lengths, last: None }
    }

    /// The same files with the lengths of recorded lines and movies, which takes some seconds to read.
    ///
    /// # Errors
    ///
    /// Fails when they can't be read.
    pub fn with_lengths(self) -> Result<Self, PlayError> {
        let lengths = Arc::new(Lengths::read(self.install.resources())?);
        Ok(Self { lengths, last: None, ..self })
    }

    /// The install.
    pub fn install(&self) -> &Install {
        &self.install
    }

    /// Which of the two games it is.
    pub fn game(&self) -> Game {
        self.install.game()
    }

    /// The files of the module that was needed last.
    pub fn content(&self) -> Option<&Arc<Content>> {
        self.last.as_ref().map(|(_, content)| content)
    }
}

impl Library for Files {
    fn module(&mut self, name: ResRef) -> Result<&Content, PlayError> {
        if self.last.as_ref().is_none_or(|(last, _)| *last != name) {
            let mut resources = self.install.resources().clone();
            if !name.is_empty() {
                resources.mount_module(name, None)?;
            }
            let content = Content::read(self.install.game(), Arc::clone(&self.texts), &resources)?;
            self.last = Some((name, Arc::new(content.with_lengths(Arc::clone(&self.lengths)))));
        }
        let (_, content) = self.last.as_ref().expect("it was just read");
        Ok(content)
    }
}

/// Makes one step. When the party leaves the module with it, the next one is opened, too.
///
/// # Errors
///
/// Fails when a module can't be opened. The party stays where it was, and still wants to go there.
pub fn make_step(
    world: &mut World,
    library: &mut impl Library,
    input: &StepInput,
    output: &mut Output,
) -> Result<(), PlayError> {
    step(world, library.module(world.module.name)?, input, output);
    match world.destination.clone() {
        Some(destination) => open_module(world, library, &destination),
        None => Ok(()),
    }
}

/// Lets the party arrive in a module.
///
/// # Errors
///
/// Fails when the module or its area can't be read. The world is unchanged then.
pub fn open_module(world: &mut World, library: &mut impl Library, destination: &Destination) -> Result<(), PlayError> {
    let content = library.module(destination.module)?;
    module::open(world, content, destination).map_err(|cause| PlayError::Module { module: destination.module, cause })
}

/// Why a game can't go on.
#[derive(Debug)]
pub enum PlayError {
    /// The files of the game can't be read.
    Files(ReadError),
    /// A module can't be opened.
    Module {
        /// The module.
        module: ResRef,
        /// Why.
        cause: OpenError,
    },
    /// A saved game can't be loaded.
    Save(LoadError),
    /// The route after which another one begins has left no end.
    NotPlayed(String),
    /// Something that a start in the middle of a story needs, and that isn't there.
    NotInTheGame(String),
}

impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Files(error) => error.fmt(f),
            Self::Module { module, cause } => write!(f, "{module}: {cause}"),
            Self::Save(error) => error.fmt(f),
            Self::NotPlayed(route) => write!(f, "it begins where {route} ends, which has to be played first"),
            Self::NotInTheGame(what) => write!(f, "there is no such thing in the game: {what}"),
        }
    }
}

impl std::error::Error for PlayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Files(error) => Some(error),
            Self::Module { cause, .. } => Some(cause),
            Self::Save(error) => Some(error),
            Self::NotPlayed(_) | Self::NotInTheGame(_) => None,
        }
    }
}

impl From<ReadError> for PlayError {
    fn from(error: ReadError) -> Self {
        Self::Files(error)
    }
}

impl From<LoadError> for PlayError {
    fn from(error: LoadError) -> Self {
        Self::Save(error)
    }
}
