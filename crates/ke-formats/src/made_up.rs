//! Files made up for tests: a small installed game, and its texts.

use std::fs;
use std::path::Path;

use crate::{Game, ResId, ResRef, ResType, StoredName};

/// Writes a small game to a folder: its program, and an archive that holds these files, such as `("mainmenu.gui", bytes)`.
///
/// # Panics
///
/// Panics when the folder can't be written, and when a name isn't one that a resource can have.
pub fn install(folder: &Path, game: Game, files: &[(&str, Vec<u8>)]) {
    let program = match game {
        Game::K1 => "swkotor.exe",
        Game::K2 => "swkotor2.exe",
    };
    let (key, bif) = key_and_bif(files);
    fs::create_dir_all(folder.join("data")).expect("the folder for the test can be written");
    for (place, bytes) in [("chitin.key", key), ("data/base.bif", bif), (program, Vec::new())] {
        fs::write(folder.join(place), bytes).expect("the folder for the test can be written");
    }
}

/// A key file that lists these files, and the archive that holds them.
fn key_and_bif(files: &[(&str, Vec<u8>)]) -> (Vec<u8>, Vec<u8>) {
    let count = files.len() as u32;
    let mut bif = b"BIFFV1  ".to_vec();
    bif.extend(words(&[count, 0, 20]));
    let mut offset = 20 + count * 16;
    for (number, (_, content)) in (0..).zip(files) {
        bif.extend(words(&[number, offset, content.len() as u32, 0]));
        offset += content.len() as u32;
    }
    files.iter().for_each(|(_, content)| bif.extend(content));

    let path = b"data\\base.bif\0";
    let mut key = b"KEY V1  ".to_vec();
    key.extend(words(&[1, count, 64, 76 + path.len() as u32]));
    key.resize(64, 0);
    key.extend(words(&[bif.len() as u32, 76]));
    key.extend((path.len() as u16).to_le_bytes());
    key.extend(1_u16.to_le_bytes());
    key.extend(path);
    for (number, (name, _)) in (0_u32..).zip(files) {
        let (name, extension) = name.split_once('.').expect("a name with an extension");
        let id =
            ResId::new(ResRef::new(name).expect("short"), ResType::from_extension(extension).expect("a known type"));
        key.extend(StoredName::from(id.name).to_bytes());
        key.extend(id.kind.0.to_le_bytes());
        key.extend(number.to_le_bytes());
    }
    (key, bif)
}

/// The file `dialog.tlk` with these texts, in English.
pub fn talk_table(texts: &[&str]) -> Vec<u8> {
    let count = texts.len() as u32;
    let mut file = b"TLK V3.0".to_vec();
    file.extend(words(&[0, count, 20 + count * 40]));
    let mut offset = 0;
    for text in texts {
        // The entry has a text, and neither a sound nor a length.
        file.extend(words(&[1, 0, 0, 0, 0, 0, 0, offset, text.len() as u32, 0]));
        offset += text.len() as u32;
    }
    texts.iter().for_each(|text| file.extend(text.as_bytes()));
    file
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}
