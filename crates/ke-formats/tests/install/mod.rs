//! Every resource of an install, for the tests that read whole games.

use std::fs;
use std::path::{Path, PathBuf};

use ke_formats::{Reader, ResId, ResRef, ResType, Result};

/// Hands every resource of the install that the environment variable names to `visit`, with a name that says where it is.
/// Archives within archives, as in saves, are opened too.
pub fn resources(variable: &str, visit: &mut dyn FnMut(&str, ResId, &[u8])) {
    let root = PathBuf::from(std::env::var_os(variable).expect("the environment variable names the install"));
    bifs(&root, visit).expect("the key file and the BIF files are whole");
    folder(&root, visit);
}

/// The same for one folder and the archives in it.
pub fn folder(path: &Path, visit: &mut dyn FnMut(&str, ResId, &[u8])) {
    let entries = fs::read_dir(path).expect("a readable folder");
    let mut entries: Vec<_> = entries.map(|entry| entry.expect("a readable entry").path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            folder(&path, visit);
            continue;
        }
        let place = path.display().to_string();
        let read = || fs::read(&path).expect("a readable file");
        let name = path.file_stem().and_then(|name| ResRef::new(name.to_str()?)).unwrap_or_default();
        match path.extension().and_then(|extension| ResType::from_extension(extension.to_str()?)) {
            Some(ResType::RIM | ResType::ERF | ResType::MOD | ResType::SAV) => {
                archive(&place, &read(), visit).expect("a whole archive");
            }
            // The key file has its own function, and sound and movies are too large to read for nothing.
            None | Some(ResType::KEY | ResType::BIF | ResType::BIK | ResType::WAV) => {}
            Some(kind) => visit(&place, ResId::new(name, kind), &read()),
        }
    }
}

fn bifs(root: &Path, visit: &mut dyn FnMut(&str, ResId, &[u8])) -> Result<()> {
    let key = fs::read(root.join("chitin.key")).expect("the install has a key file");
    let start = Reader::new("KEY", &key);
    let mut header = start.at(8)?;
    let (bifs, keys, bifs_at, keys_at) = (header.u32()?, header.u32()?, header.u32()?, header.u32()?);
    let mut keys_of_bif = vec![Vec::new(); bifs as usize];
    let mut entry = start.at(keys_at as usize)?;
    for _ in 0..keys {
        let id = ResId::new(entry.resref()?, ResType(entry.u16()?));
        let place = entry.u32()?;
        keys_of_bif[(place >> 20) as usize].push((id, place & 0xf_ffff));
    }
    for (bif, keys) in keys_of_bif.iter().enumerate() {
        let mut entry = start.at(bifs_at as usize + bif * 12 + 4)?;
        let (name, length) = (entry.u32()?, entry.u16()?);
        let name = String::from_utf8_lossy(start.at(name as usize)?.bytes(length.into())?).replace('\\', "/");
        let name = name.trim_end_matches('\0');
        let bytes = fs::read(root.join(name)).expect("the BIF file exists");
        let start = Reader::new("BIF", &bytes);
        let table = start.at(16)?.u32()?;
        for (id, index) in keys {
            let mut entry = start.at(table as usize + *index as usize * 16 + 4)?;
            let (offset, size) = (entry.u32()?, entry.u32()?);
            visit(&format!("{name}/{id}"), *id, start.at(offset as usize)?.bytes(size as usize)?);
        }
    }
    Ok(())
}

fn archive(name: &str, bytes: &[u8], visit: &mut dyn FnMut(&str, ResId, &[u8])) -> Result<()> {
    let start = Reader::new("archive", bytes);
    let mut entries = Vec::new();
    if bytes.starts_with(b"RIM ") {
        let mut header = start.at(12)?;
        let (count, table) = (header.u32()?, header.u32()?);
        let mut entry = start.at(if table == 0 { 120 } else { table as usize })?;
        for _ in 0..count {
            let id = ResId::new(entry.resref()?, ResType(entry.u32()? as u16));
            entry.u32()?;
            entries.push((id, entry.u32()?, entry.u32()?));
        }
    } else {
        let count = start.at(16)?.u32()?;
        let mut header = start.at(24)?;
        let (mut key, resources) = (start.at(header.u32()? as usize)?, header.u32()?);
        for _ in 0..count {
            let name = key.resref()?;
            let index = key.u32()?;
            let id = ResId::new(name, ResType(key.u16()?));
            key.u16()?;
            let mut place = start.at(resources as usize + index as usize * 8)?;
            entries.push((id, place.u32()?, place.u32()?));
        }
    }
    for (id, offset, size) in entries {
        let bytes = start.at(offset as usize)?.bytes(size as usize)?;
        let name = format!("{name}/{id}");
        if id.kind == ResType::SAV && bytes.get(4..8) == Some(b"V1.0") {
            archive(&name, bytes, visit)?;
        } else {
            visit(&name, id, bytes);
        }
    }
    Ok(())
}
