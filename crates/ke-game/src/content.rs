use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

use ke_formats::{FormatError, Game, ResId, ResRef, ResType};
use ke_script::Program;

/// Everything a step may need to know from the files of the game.
///
/// All of it is in memory before the step that needs it: a module brings its own files, and the general ones stay. A
/// file is decoded when something first asks for it, which depends on nothing but its bytes. A step never waits for the
/// disk, so the speed of a disk never changes a result.
pub struct Content {
    game: Game,
    entries: BTreeMap<ResId, Entry>,
}

struct Entry {
    bytes: Arc<[u8]>,
    /// The decoded form, or nothing when the file is damaged.
    decoded: OnceLock<Option<Box<dyn Any + Send + Sync>>>,
}

/// A type that is decoded from a file of the game.
///
/// To let the simulation use a new type of content, implement this for it. Nothing else has to know.
pub trait Resource: Send + Sync + Sized + 'static {
    /// The type of its files.
    const KIND: ResType;

    /// Decodes a file.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged.
    fn read(name: ResRef, file: &[u8]) -> Result<Self, FormatError>;
}

impl Resource for Arc<Program> {
    const KIND: ResType = ResType::NCS;

    fn read(name: ResRef, file: &[u8]) -> Result<Self, FormatError> {
        Program::read(name, file)
    }
}

impl Content {
    /// Content of a game that has nothing in it yet.
    pub fn new(game: Game) -> Self {
        Self { game, entries: BTreeMap::new() }
    }

    /// The game it belongs to.
    pub fn game(&self) -> Game {
        self.game
    }

    /// Takes in a file. One of the same name and type is replaced.
    pub fn add(&mut self, id: ResId, file: impl Into<Arc<[u8]>>) {
        self.entries.insert(id, Entry { bytes: file.into(), decoded: OnceLock::new() });
    }

    /// Takes in content that is already decoded, as tests make it.
    pub fn insert<T: Resource>(&mut self, name: ResRef, value: T) {
        let decoded = OnceLock::from(Some(Box::new(value) as Box<dyn Any + Send + Sync>));
        self.entries.insert(ResId::new(name, T::KIND), Entry { bytes: Arc::default(), decoded });
    }

    /// The content with this name, unless there is no such file or it is damaged.
    pub fn get<T: Resource>(&self, name: ResRef) -> Option<&T> {
        let entry = self.entries.get(&ResId::new(name, T::KIND))?;
        let decoded = entry.decoded.get_or_init(|| match T::read(name, &entry.bytes) {
            Ok(value) => Some(Box::new(value)),
            Err(error) => {
                ke_log::error!("{name}.{}: {error}", T::KIND);
                None
            }
        });
        decoded.as_ref()?.downcast_ref()
    }

    /// The names of all files of a type.
    pub fn names(&self, kind: ResType) -> impl Iterator<Item = ResRef> {
        self.entries.keys().filter(move |id| id.kind == kind).map(|id| id.name)
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Content({:?}, {} files)", self.game, self.entries.len())
    }
}
