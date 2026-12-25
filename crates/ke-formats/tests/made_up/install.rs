//! An install made up for a test.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use ke_formats::{ArchiveKind, ArchiveWriter, ErfStamp, Install, ResId, ResRef, ResType, RimLayout, StoredName};

/// A folder that is deleted at the end of the test.
pub struct TestInstall(pub PathBuf);

impl Drop for TestInstall {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn id(name: &str) -> ResId {
    let (name, extension) = name.split_once('.').expect("a name with an extension");
    ResId::new(ResRef::new(name).expect("short"), ResType::from_extension(extension).expect("a known type"))
}

pub fn resref(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

/// An archive in which every resource contains the place it lies in.
pub fn archive(place: &str, names: &[&str]) -> Vec<u8> {
    let mut writer = ArchiveWriter::new();
    for name in names {
        let id = id(name);
        writer.add(StoredName::from(id.name), id.kind, place.as_bytes());
    }
    if place.ends_with(".rim") {
        writer.into_rim(RimLayout::Spaced)
    } else if place.ends_with(".erf") {
        writer.into_erf(ArchiveKind::Erf, ErfStamp::default())
    } else {
        writer.into_erf(ArchiveKind::Mod, ErfStamp::default())
    }
}

/// A key file that lists `names`, and the BIF file with their contents.
pub fn key_and_bif(names: &[&str]) -> (Vec<u8>, Vec<u8>) {
    let words = |values: &[u32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let (count, content) = (names.len() as u32, b"data/base.bif");
    let mut bif = b"BIFFV1  ".to_vec();
    bif.extend(words(&[count, 0, 20]));
    for number in 0..count {
        bif.extend(words(&[number, 20 + count * 16, content.len() as u32, 0]));
    }
    bif.extend(content);

    let path = b"data\\base.bif\0";
    let mut key = b"KEY V1  ".to_vec();
    key.extend(words(&[1, count, 64, 76 + path.len() as u32]));
    key.resize(64, 0);
    key.extend(words(&[bif.len() as u32, 76]));
    key.extend((path.len() as u16).to_le_bytes());
    key.extend(1_u16.to_le_bytes());
    key.extend(path);
    for (number, name) in (0_u32..).zip(names) {
        let id = id(name);
        key.extend(StoredName::from(id.name).to_bytes());
        key.extend(id.kind.0.to_le_bytes());
        key.extend(number.to_le_bytes());
    }
    (key, bif)
}

impl TestInstall {
    /// An install whose files contain the names after them. Every loose file contains its own path.
    pub fn new(test: &str, base: &[&str], files: &[(&str, &[&str])]) -> Self {
        // Tests can run side by side in one process and use a name twice.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let this = Self(std::env::temp_dir().join(format!("ke-formats-{test}-{}-{number}", std::process::id())));
        let _ = fs::remove_dir_all(&this.0);
        let (key, bif) = key_and_bif(base);
        this.write("chitin.key", &key);
        this.write("data/base.bif", &bif);
        if !files.iter().any(|(place, _)| *place == "swkotor2.exe") {
            this.write("swkotor.exe", b"");
        }
        for (place, names) in files {
            this.write(place, &if names.is_empty() { place.as_bytes().to_vec() } else { archive(place, names) });
        }
        this
    }

    pub fn write(&self, place: &str, bytes: &[u8]) {
        let path = self.0.join(place);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the temporary folder can be written");
        fs::write(path, bytes).expect("the temporary folder can be written");
    }

    pub fn open(&self) -> Install {
        Install::open(&self.0).expect("the made-up install is complete")
    }
}

/// The name in the base game of the tests that don't care for it.
pub const X: &[&str] = &["x.tga"];
