use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::archive::first_of_each;
use crate::{ReadError, ResId, ResRef, ResType};

/// The loose files of one folder. Files in folders below it don't count.
#[derive(Debug)]
pub(crate) struct Folder {
    path: PathBuf,
    pub(crate) files: Vec<LooseFile>,
    index: HashMap<ResId, u32>,
}

#[derive(Debug)]
pub(crate) struct LooseFile {
    pub(crate) id: ResId,
    pub(crate) name: String,
    pub(crate) size: u64,
}

impl Folder {
    /// Lists the files that are resources. `None` when there is no such folder.
    pub(crate) fn open(path: &Path) -> Result<Option<Self>, ReadError> {
        let failed = |cause| ReadError::File { path: path.into(), cause };
        let list = match fs::read_dir(path) {
            Ok(list) => list,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed(error)),
        };
        let mut files = Vec::new();
        for file in list {
            let file = file.map_err(failed)?;
            let details = file.metadata().map_err(failed)?;
            let Ok(name) = file.file_name().into_string() else { continue };
            if let Some(id) = resource_of(&name)
                && !details.is_dir()
            {
                files.push(LooseFile { id, name, size: details.len() });
            }
        }
        let index = first_of_each(files.iter().map(|file| file.id));
        Ok(Some(Self { path: path.into(), files, index }))
    }

    pub(crate) fn position(&self, id: ResId) -> Option<u32> {
        self.index.get(&id).copied()
    }

    pub(crate) fn read(&self, file: &LooseFile) -> Result<Vec<u8>, ReadError> {
        let path = self.path.join(&file.name);
        fs::read(&path).map_err(|cause| ReadError::File { path, cause })
    }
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
