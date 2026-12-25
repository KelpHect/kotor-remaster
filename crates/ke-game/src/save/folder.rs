//! The folder with the saved games.
//!
//! A save is one file in a folder of its own: a mark, then three parts with their lengths before them. These are the
//! header, the picture, and the world as [`World::store`] gives it. The new file is written beside the old one, read back and
//! compared, and only then takes its place. So neither a crash nor a full disk ever costs a save.

use std::error::Error;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use ke_formats::gff::Gff;
use ke_formats::save::SaveInfo;
use ke_formats::{CodePage, ReadError, ResRef};
use ke_frame::SaveView;
use ke_reflect::binary::{from_document, to_document};

use super::header::{Header, seconds};
use super::{LoadError, OriginalSave};
use crate::world::World;

/// The name of the file with a save.
const FILE: &str = "game.save";

/// Its first bytes.
const MARK: [u8; 8] = *b"KE SAVE\n";

/// The folder in which all saved games of K1 or of K2 are.
///
/// The names in it are those of the original: six digits for the number of a save, a hyphen, and a word. Saves of the
/// original can be there, too. They are listed and loaded like ours, but nothing ever changes them.
#[derive(Clone, Debug)]
pub struct Saves {
    folder: PathBuf,
}

/// Where a game is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot<'a> {
    /// The place of the quick save.
    Quick,
    /// The place where the game saves itself.
    Automatic,
    /// A new place.
    New,
    /// In place of the save in this folder.
    Old(&'a str),
}

/// A saved game that was read.
#[derive(Debug)]
pub enum Save {
    /// One of ours: the game goes on with the next step. When [`World::destination`] is set, the party was on its way, and
    /// that module has to be opened first.
    Own(Box<World>),
    /// One of the original.
    Original(Box<OriginalSave>),
}

/// Why a game can't be saved.
#[derive(Debug)]
pub struct SaveError {
    /// The file or folder.
    pub path: PathBuf,
    /// What Windows says.
    pub cause: io::Error,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.cause)
    }
}

impl Error for SaveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

impl Saves {
    /// The saves in this folder. It needn't exist before the first save.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    /// All saves, in the order of their names (K1 0x006cc160). Texts in saves of the original are in the code page of the
    /// installed game. What can't be read isn't in the list.
    ///
    /// The picture of a save is called `save:` and the name of its folder, when it has one of its own: see
    /// [`Self::picture`].
    pub fn list(&self, page: CodePage) -> Vec<SaveView> {
        let mut names = self.names();
        names.sort_by_key(|name| name.to_uppercase());
        names.iter().filter_map(|name| self.view(name, page)).collect()
    }

    fn names(&self) -> Vec<String> {
        let folders = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        folders.filter(|entry| entry.path().is_dir()).filter_map(|entry| entry.file_name().into_string().ok()).collect()
    }

    fn view(&self, name: &str, page: CodePage) -> Option<SaveView> {
        let folder = self.folder.join(name);
        let number = number(name)?;
        let own_picture = || format!("save:{name}");
        if folder.join(FILE).is_file() {
            let (header, picture) = open(&folder.join(FILE)).inspect_err(|error| ke_log::warn!("{error}")).ok()?;
            return Some(SaveView {
                folder: name.to_owned(),
                number,
                name: header.name,
                area: header.area,
                played: header.played,
                portraits: header.portraits.iter().map(ResRef::to_string).collect(),
                picture: match header.screen {
                    Some(screen) if picture.length == 0 => screen.to_string(),
                    _ => own_picture(),
                },
                has_cheated: header.has_cheated,
                is_modded: false,
                hero: header.hero,
                saved: header.saved,
            });
        }
        let information = Gff::read(&fs::read(folder.join("savenfo.res")).ok()?).ok()?;
        let information = SaveInfo::read(&information.root, page);
        let has_picture = folder.join("Screen.tga").is_file();
        Some(SaveView {
            folder: name.to_owned(),
            number,
            name: information.name,
            area: information.area_name,
            played: information.time_played,
            portraits: information.portraits.iter().filter(|name| !name.is_empty()).map(ResRef::to_string).collect(),
            picture: if has_picture { own_picture() } else { information.screenshot },
            has_cheated: information.cheats & 1 != 0,
            is_modded: information.cheats & 2 != 0,
            hero: information.k2_player_name,
            saved: information.timestamp.map_or(0, seconds),
        })
    }

    /// The picture of the moment in which a game was saved: a TGA file.
    pub fn picture(&self, name: &str) -> Option<Vec<u8>> {
        let folder = self.path(name).ok()?;
        if !folder.join(FILE).is_file() {
            return fs::read(folder.join("Screen.tga")).ok();
        }
        let (_, mut picture) = open(&folder.join(FILE)).ok()?;
        picture.read().ok().filter(|picture| !picture.is_empty())
    }

    /// Reads a save.
    ///
    /// # Errors
    ///
    /// Fails when there is none, or when a file is missing, damaged or from a newer program.
    pub fn load(&self, name: &str) -> Result<Save, LoadError> {
        let folder = self.path(name).map_err(|error| ReadError::File { path: error.path, cause: error.cause })?;
        let file = folder.join(FILE);
        if !file.is_file() {
            return OriginalSave::read(&folder).map(|save| Save::Original(Box::new(save)));
        }
        let (_, picture) = open(&file)?;
        let broken = |cause| LoadError::File(ReadError::File { path: file.clone(), cause });
        let world = picture.next().and_then(|mut world| world.read()).map_err(broken)?;
        let mut world = World::restore(&world).map_err(LoadError::World)?;
        world.campaign.note_save();
        Ok(Save::Own(Box::new(world)))
    }

    /// Saves a game and gives back the name of its folder. `picture` is a TGA file, or empty when there is none.
    ///
    /// Until everything has worked, the save that was there before stays as it is.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written, or isn't the same when it is read back.
    pub fn save(&self, slot: Slot<'_>, header: &Header, picture: &[u8], world: &World) -> Result<String, SaveError> {
        let name = match slot {
            Slot::Quick => "000000 - QUICKSAVE".to_owned(),
            Slot::Automatic => "000001 - AUTOSAVE".to_owned(),
            Slot::Old(name) if self.path(name)?.join(FILE).is_file() => name.to_owned(),
            // What the original has written stays, whoever asks.
            Slot::New | Slot::Old(_) => self.new_name(),
        };
        let folder = self.folder.join(&name);
        let (file, new) = (folder.join(FILE), folder.join("game.new"));
        let failed = |path: &Path| {
            let path = path.to_owned();
            move |cause| SaveError { path, cause }
        };
        fs::create_dir_all(&folder).map_err(failed(&folder))?;
        let mut content = MARK.to_vec();
        for part in [&to_document(header), picture, &world.store()] {
            content.extend((part.len() as u32).to_le_bytes());
            content.extend(part);
        }
        let written = write_and_check(&new, &content).and_then(|()| fs::rename(&new, &file));
        if let Err(cause) = written {
            // It may be the disk that is full. Nobody needs what is left of the new file.
            let _ = fs::remove_file(&new);
            return Err(SaveError { path: file, cause });
        }
        Ok(name)
    }

    /// Deletes a save with its folder.
    ///
    /// # Errors
    ///
    /// Fails when there is none, or when Windows can't delete it.
    pub fn delete(&self, name: &str) -> Result<(), SaveError> {
        let folder = self.path(name)?;
        fs::remove_dir_all(&folder).map_err(|cause| SaveError { path: folder, cause })
    }

    /// The name for a new save (K1 0x006c8790): one number more than the highest, and beyond 999 the first that is free.
    /// The player sees a number less, because 0 and 1 aren't for him.
    fn new_name(&self) -> String {
        let taken: Vec<u32> = self.names().iter().filter_map(|name| number(name)).collect();
        let next = taken.iter().max().map_or(2, |highest| highest.saturating_add(1).max(2));
        let next = if next <= 999 { next } else { (2..).find(|number| !taken.contains(number)).unwrap_or(next) };
        format!("{next:06} - Game{}", next - 1)
    }

    /// The folder of a save. Its name comes from outside and must not lead anywhere else.
    fn path(&self, name: &str) -> Result<PathBuf, SaveError> {
        let path = self.folder.join(name);
        let mut parts = Path::new(name).components();
        let is_one = matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None));
        if is_one && number(name).is_some() && path.is_dir() {
            Ok(path)
        } else {
            Err(SaveError { path, cause: io::ErrorKind::NotFound.into() })
        }
    }
}

/// The number at the start of a folder's name.
fn number(name: &str) -> Option<u32> {
    let digits = name.split(' ').next()?;
    digits.bytes().all(|byte| byte.is_ascii_digit()).then(|| digits.parse().ok())?
}

fn write_and_check(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(content)?;
    // Windows holds writes back. The old file goes only when the new one is on the disk.
    file.sync_all()?;
    drop(file);
    if fs::read(path)? == content { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
}

/// A part of a save that wasn't read yet.
struct Part {
    file: File,
    /// Where it starts.
    start: u64,
    length: u32,
}

impl Part {
    /// The part that has its length here.
    fn at(mut file: File, place: u64) -> io::Result<Self> {
        file.seek(SeekFrom::Start(place))?;
        let mut length = [0; 4];
        file.read_exact(&mut length)?;
        Ok(Self { file, start: place + 4, length: u32::from_le_bytes(length) })
    }

    fn read(&mut self) -> io::Result<Vec<u8>> {
        // A damaged length must not ask for more than there is.
        let mut bytes = Vec::new();
        self.file.seek(SeekFrom::Start(self.start))?;
        (&mut self.file).take(self.length.into()).read_to_end(&mut bytes)?;
        if bytes.len() == self.length as usize { Ok(bytes) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
    }

    fn next(self) -> io::Result<Self> {
        Self::at(self.file, self.start + u64::from(self.length))
    }
}

/// Reads the header of a save and finds its picture.
fn open(path: &Path) -> Result<(Header, Part), LoadError> {
    let broken = |cause| LoadError::File(ReadError::File { path: path.to_owned(), cause });
    let mut file = File::open(path).map_err(broken)?;
    let mut mark = [0; MARK.len()];
    file.read_exact(&mut mark).map_err(broken)?;
    if mark != MARK {
        return Err(broken(io::ErrorKind::InvalidData.into()));
    }
    let mut header = Part::at(file, MARK.len() as u64).map_err(broken)?;
    let bytes = header.read().map_err(broken)?;
    Ok((from_document(&bytes).map_err(LoadError::World)?, header.next().map_err(broken)?))
}
