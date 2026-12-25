use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::archive::first_of_each;
use crate::{ReadError, ResId, ResRef, ResType};

/// The loose files of one folder.
#[derive(Debug)]
pub(crate) struct Folder {
    path: PathBuf,
    /// Whether the folders right below it count as well.
    with_inner: bool,
    pub(crate) files: Vec<LooseFile>,
    index: HashMap<ResId, u32>,
}

#[derive(Debug)]
pub(crate) struct LooseFile {
    pub(crate) id: ResId,
    /// Its path in the folder.
    pub(crate) name: String,
    pub(crate) size: u64,
}

impl Folder {
    /// Lists the files that are resources. `None` when there is no such folder.
    pub(crate) fn open(path: &Path) -> Result<Option<Self>, ReadError> {
        Ok(contents(path)?.map(|contents| Self::new(path, false, contents.files)))
    }

    /// Lists the files in the folder and, behind them, those in the folders right below it.
    pub(crate) fn open_with_inner(path: &Path) -> Result<Option<Self>, ReadError> {
        let Some(mut outer) = contents(path)? else { return Ok(None) };
        for folder in outer.folders {
            let inner = contents(&path.join(&folder))?.unwrap_or_default();
            let files = inner.files.into_iter();
            outer.files.extend(files.map(|file| LooseFile { name: format!("{folder}/{}", file.name), ..file }));
        }
        Ok(Some(Self::new(path, true, outer.files)))
    }

    /// Lists the files of the folder and of all folders in it. Each comes with its path in the first one, such as `a/b`.
    pub(crate) fn open_all(path: &Path) -> Result<Vec<(String, Self)>, ReadError> {
        let (mut waiting, mut found) = (vec![String::new()], Vec::new());
        while let Some(name) = waiting.pop() {
            let place = path.join(&name);
            let Some(contents) = contents(&place)? else { continue };
            let inner = |folder: String| if name.is_empty() { folder } else { format!("{name}/{folder}") };
            waiting.extend(contents.folders.into_iter().map(inner));
            found.push((name, Self::new(&place, false, contents.files)));
        }
        Ok(found)
    }

    /// Lists the same folder again. It is empty when it is gone.
    pub(crate) fn reopen(&self) -> Result<Self, ReadError> {
        let open = if self.with_inner { Self::open_with_inner } else { Self::open };
        Ok(open(&self.path)?.unwrap_or_else(|| Self::new(&self.path, self.with_inner, Vec::new())))
    }

    /// The file `name` alone. `None` when there is no such file.
    pub(crate) fn one_file(path: &Path, id: ResId, name: String) -> Option<Self> {
        let details = fs::metadata(path.join(&name)).ok().filter(|details| details.is_file())?;
        Some(Self::new(path, false, vec![LooseFile { id, name, size: details.len() }]))
    }

    fn new(path: &Path, with_inner: bool, files: Vec<LooseFile>) -> Self {
        let index = first_of_each(files.iter().map(|file| file.id));
        Self { path: path.into(), with_inner, files, index }
    }

    pub(crate) fn position(&self, id: ResId) -> Option<u32> {
        self.index.get(&id).copied()
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn path_of(&self, file: &LooseFile) -> PathBuf {
        self.path.join(&file.name)
    }

    pub(crate) fn read(&self, file: &LooseFile) -> Result<Vec<u8>, ReadError> {
        let path = self.path_of(file);
        fs::read(&path).map_err(|cause| ReadError::File { path, cause })
    }
}

#[derive(Default)]
struct Contents {
    files: Vec<LooseFile>,
    folders: Vec<String>,
}

/// What lies in a folder, in the order Windows lists it. `None` when there is no such folder.
fn contents(path: &Path) -> Result<Option<Contents>, ReadError> {
    let failed = |cause| ReadError::File { path: path.into(), cause };
    let list = match fs::read_dir(path) {
        Ok(list) => list,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    let mut contents = Contents::default();
    for file in list {
        let file = file.map_err(failed)?;
        let details = file.metadata().map_err(failed)?;
        let Ok(name) = file.file_name().into_string() else { continue };
        if details.is_dir() {
            contents.folders.push(name);
        } else if let Some(id) = resource_of(&name) {
            contents.files.push(LooseFile { id, name, size: details.len() });
        }
    }
    Ok(Some(contents))
}

/// Which resource a loose file is.
///
/// As in the games, the name ends at the first dot and is cut at 16 letters, and three letters after the dot are the
/// type, whatever follows (K1 0x004065a0, 0x00406650).
fn resource_of(file_name: &str) -> Option<ResId> {
    let (name, rest) = file_name.split_once('.')?;
    let kind = ResType::from_extension(rest.get(..3)?)?;
    let name = ResRef::from_bytes(name.as_bytes().get(..16).unwrap_or(name.as_bytes()))?;
    (!name.is_empty()).then_some(ResId::new(name, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_loose_files_as_the_games_do() {
        let name = |file| resource_of(file).map(|id| id.to_string());
        assert_eq!(name("Appearance.2DA").as_deref(), Some("appearance.2da"));
        assert_eq!(name("p_bastila.tga.bak").as_deref(), Some("p_bastila.tga"), "the first dot ends the name");
        assert_eq!(name("a_very_long_texture_name.tpc").as_deref(), Some("a_very_long_text.tpc"));
        for file in ["readme", ".tga", "notes.md", "picture.jpeg", "çedilla.tga"] {
            assert_eq!(name(file), None, "{file}");
        }
    }
}
