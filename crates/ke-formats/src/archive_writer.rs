use crate::archive::MAX_RESOURCES;
use crate::{ArchiveKind, ErfStamp, ResType, StoredName};

/// Collects resources and lays them out as an archive, byte for byte as the shipped files and the games' saves are.
#[derive(Clone, Debug, Default)]
pub struct ArchiveWriter {
    entries: Vec<(StoredName, ResType, usize)>,
    /// The resources one after the other.
    data: Vec<u8>,
}

/// How a RIM file spaces its resources. All shipped files follow one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RimLayout {
    /// A gap of 16 to 19 bytes that ends at a multiple of 4: nearly all files.
    Spaced,
    /// The same gap, extended to a multiple of 128: the `dx` files in the folder `rims` of K1.
    Aligned,
    /// No gaps: five files of K2.
    Packed,
}

impl ArchiveWriter {
    /// Starts without resources.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a resource behind the others.
    ///
    /// # Panics
    ///
    /// Panics when there are more resources than the games can address in one file, 16384.
    pub fn add(&mut self, name: impl Into<StoredName>, kind: ResType, bytes: &[u8]) {
        assert!(self.entries.len() < MAX_RESOURCES, "an archive holds at most {MAX_RESOURCES} resources");
        self.entries.push((name.into(), kind, bytes.len()));
        self.data.extend_from_slice(bytes);
    }

    /// The file in the format ERF: list of names, list of places, then the resources without gaps
    /// (K1 0x005dd080, 0x005dda50, 0x005ddbc0).
    ///
    /// # Panics
    ///
    /// Panics when `kind` is a RIM, or when the file would reach 4 GiB.
    pub fn into_erf(self, kind: ArchiveKind, stamp: ErfStamp) -> Vec<u8> {
        assert_ne!(kind, ArchiveKind::Rim, "into_rim writes RIM files");
        let count = self.entries.len();
        let (names, places) = (160, 160 + count * 24);
        let mut file = Vec::with_capacity(places + count * 8 + self.data.len());
        file.extend(kind.signature());
        file.extend(b"V1.0");
        for value in
            [0, 0, small(count), small(names), small(names), small(places), stamp.year, stamp.day, stamp.description]
        {
            file.extend(value.to_le_bytes());
        }
        file.resize(names, 0);
        for (number, (name, kind, _)) in self.entries.iter().enumerate() {
            file.extend(name.to_bytes());
            file.extend(small(number).to_le_bytes());
            file.extend(kind.0.to_le_bytes());
            file.extend([0; 2]);
        }
        let mut offset = places + count * 8;
        for (_, _, size) in &self.entries {
            file.extend(small(offset).to_le_bytes());
            file.extend(small(*size).to_le_bytes());
            offset += size;
        }
        file.extend(self.data);
        file
    }

    /// The file in the format RIM: list of resources, then the resources with the gaps of `layout`.
    ///
    /// # Panics
    ///
    /// Panics when the file would reach 4 GiB.
    pub fn into_rim(self, layout: RimLayout) -> Vec<u8> {
        let count = self.entries.len();
        let list = 120;
        let mut file = Vec::new();
        file.extend(b"RIM V1.0");
        for value in [0, small(count), small(list), u32::from(layout == RimLayout::Aligned)] {
            file.extend(value.to_le_bytes());
        }
        file.resize(list + count * 32, 0);
        let mut data = &self.data[..];
        for (number, (name, kind, size)) in self.entries.iter().enumerate() {
            // The gap before the first resource is shorter.
            let gap = if number == 0 { 8 } else { 16 };
            let offset = match layout {
                RimLayout::Spaced => file.len().next_multiple_of(4) + gap,
                RimLayout::Aligned => (file.len().next_multiple_of(4) + gap).next_multiple_of(128),
                RimLayout::Packed => file.len(),
            };
            let entry = &mut file[list + number * 32..][..32];
            entry[..16].copy_from_slice(&name.to_bytes());
            let fields = [kind.0.into(), small(number), small(offset), small(*size)];
            for (bytes, field) in entry[16..].as_chunks_mut().0.iter_mut().zip(fields) {
                *bytes = u32::to_le_bytes(field);
            }
            let (bytes, rest) = data.split_at(*size);
            file.resize(offset, 0);
            file.extend(bytes);
            data = rest;
        }
        if count > 0 && layout != RimLayout::Packed {
            file.extend([0; 10]);
        }
        file
    }
}

/// Offsets and sizes in archives have 32 bits.
fn small(value: usize) -> u32 {
    u32::try_from(value).expect("an archive is smaller than 4 GiB")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Archive, ResId, ResRef};

    fn sample() -> ArchiveWriter {
        let mut writer = ArchiveWriter::new();
        let name = |text| StoredName::new(text).expect("short");
        writer.add(name("Module"), ResType::IFO, b"first");
        writer.add(name("m01aa"), ResType::ARE, b"");
        writer.add(name("m01aa"), ResType::GIT, b"objects of the area");
        writer.add(name("MODULE"), ResType::IFO, b"listed twice");
        writer
    }

    fn id(name: &str, kind: ResType) -> ResId {
        ResId::new(ResRef::new(name).expect("short"), kind)
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let stamp = ErfStamp { year: 126, day: 358, description: 7 };
        let mut files = vec![(ArchiveKind::Mod, sample().into_erf(ArchiveKind::Mod, stamp))];
        for layout in [RimLayout::Spaced, RimLayout::Aligned, RimLayout::Packed] {
            files.push((ArchiveKind::Rim, sample().into_rim(layout)));
        }
        for (kind, bytes) in files {
            let archive = Archive::from_bytes("sample", bytes).expect("valid");
            assert_eq!(archive.kind(), kind);
            assert_eq!(archive.stamp(), if kind == ArchiveKind::Rim { ErfStamp::default() } else { stamp });
            let names: Vec<String> =
                archive.entries().iter().map(|entry| format!("{}.{}", entry.name, entry.id.kind)).collect();
            assert_eq!(names, ["Module.ifo", "m01aa.are", "m01aa.git", "MODULE.ifo"]);
            let read = |id| archive.find(id).map(|entry| archive.read(entry).expect("in memory"));
            assert_eq!(read(id("module", ResType::IFO)).as_deref(), Some(&b"first"[..]), "the first of two counts");
            assert_eq!(read(id("m01aa", ResType::GIT)).as_deref(), Some(&b"objects of the area"[..]));
            assert_eq!(read(id("m01aa", ResType::ARE)).as_deref(), Some(&b""[..]));
            assert_eq!(read(id("m01aa", ResType::PTH)), None);
        }
    }

    #[test]
    fn opens_an_archive_inside_an_archive() {
        let mut save = ArchiveWriter::new();
        save.add(StoredName::new("REPUTE").expect("short"), ResType::FAC, b"factions");
        save.add(
            StoredName::new("end_m01aa").expect("short"),
            ResType::SAV,
            &sample().into_erf(ArchiveKind::Mod, ErfStamp::default()),
        );
        let save =
            Archive::from_bytes("SAVEGAME.sav", save.into_erf(ArchiveKind::Mod, ErfStamp::default())).expect("valid");
        let area = save.open_inner(save.find(id("end_m01aa", ResType::SAV)).expect("listed")).expect("valid");
        assert_eq!(area.read(area.find(id("module", ResType::IFO)).expect("listed")).expect("in memory"), b"first");
        let error = save.open_inner(&save.entries()[0]).expect_err("factions aren't an archive");
        assert_eq!(
            error.to_string().replace('\\', "/"),
            "SAVEGAME.sav/repute.fac: archive, byte 0: this is neither an ERF nor a RIM file"
        );
    }

    #[test]
    fn refuses_every_cut_off_file() {
        for whole in [sample().into_erf(ArchiveKind::Erf, ErfStamp::default()), sample().into_rim(RimLayout::Packed)] {
            for length in 0..whole.len() {
                assert!(Archive::from_bytes("cut", whole[..length].to_vec()).is_err(), "{length} of {}", whole.len());
            }
        }
    }

    #[test]
    fn damaged_lists_give_errors_and_no_crash() {
        for whole in [sample().into_erf(ArchiveKind::Erf, ErfStamp::default()), sample().into_rim(RimLayout::Spaced)] {
            for place in 0..whole.len().min(320) {
                for value in [0x00, 0x7f, 0xff] {
                    let mut bytes = whole.clone();
                    bytes[place] = value;
                    if let Ok(archive) = Archive::from_bytes("damaged", bytes) {
                        for entry in archive.entries() {
                            archive.read(entry).expect("an entry that was accepted can be read");
                        }
                    }
                }
            }
        }
        let mut bytes = sample().into_erf(ArchiveKind::Erf, ErfStamp::default());
        bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        let error = Archive::from_bytes("damaged", bytes).expect_err("four billion resources");
        assert!(error.to_string().contains("lists 4294967295 resources"), "{error}");
    }
}
