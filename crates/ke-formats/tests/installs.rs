//! Reads both installed games.

use std::collections::BTreeMap;
use std::{env, fs};

use ke_formats::{Archive, ArchiveKind, ArchiveWriter, Game, Install, ResId, ResRef, ResType, RimLayout, Stream};

fn install(variable: &str) -> Install {
    Install::open(env::var(variable).expect("the variable names the folder of the game")).expect("the install is whole")
}

fn id(name: &str, kind: ResType) -> ResId {
    ResId::new(ResRef::new(name).expect("short"), kind)
}

/// How many resources lie in every top folder, and that each of them can be read whole.
fn count(install: &Install) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for resource in install.every_resource().expect("no archive is damaged") {
        let place = resource.place().into_owned();
        assert_eq!(resource.read().expect("readable").len() as u64, resource.size(), "{} in {place}", resource.id());
        *counts.entry(place.split('/').next().unwrap_or_default().to_lowercase()).or_default() += 1;
    }
    counts
}

/// Every archive below `folders`, taken apart and put together again, is the same file.
fn write_back(install: &Install, folders: &[&str]) -> usize {
    let mut written = 0;
    for folder in folders {
        for file in fs::read_dir(install.root().join(folder)).expect("the folder is there") {
            let path = file.expect("readable").path();
            let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
            if !["erf", "mod", "rim"].iter().any(|kind| extension == *kind) {
                continue;
            }
            let archive = Archive::open(&path).expect("undamaged");
            let mut writer = ArchiveWriter::new();
            for entry in archive.entries() {
                writer.add(entry.name, entry.id.kind, &archive.read(entry).expect("readable"));
            }
            let original = fs::read(&path).expect("readable");
            let same = if archive.kind() == ArchiveKind::Rim {
                let layouts = [RimLayout::Spaced, RimLayout::Aligned, RimLayout::Packed];
                layouts.into_iter().any(|layout| writer.clone().into_rim(layout) == original)
            } else {
                writer.into_erf(archive.kind(), archive.stamp()) == original
            };
            assert!(same, "{} is written differently", path.display());
            written += 1;
        }
    }
    written
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_finds_and_reads_every_resource() {
    let install = install("KOTOR_INSTALL");
    assert_eq!(install.game(), Game::K1);
    let counts = count(&install);
    let of = |place: &str| counts.get(place).copied().unwrap_or_default();
    assert_eq!((of("data"), of("modules"), of("rims")), (25_836, 20_575, 1_936), "{counts:?}");
    assert_eq!((of("lips"), of("patch.erf"), of("texturepacks")), (18_206, 97, 11_453), "{counts:?}");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_finds_and_reads_every_resource() {
    let install = install("KOTOR2_INSTALL");
    assert_eq!(install.game(), Game::K2);
    let counts = count(&install);
    let of = |place: &str| counts.get(place).copied().unwrap_or_default();
    assert_eq!((of("data"), of("modules"), of("lips")), (18_439, 12_035, 26_218), "{counts:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_archives_are_written_back_byte_for_byte() {
    assert_eq!(write_back(&install("KOTOR_INSTALL"), &["", "lips", "modules", "rims", "TexturePacks"]), 374);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_archives_are_written_back_byte_for_byte() {
    assert_eq!(write_back(&install("KOTOR2_INSTALL"), &["lips", "modules", "TexturePacks"]), 327);
}

/// The places were observed in the running game (docs/recon/10_SAVE_VFS.md, 22_DYNAMIC_P1.md).
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_uses_the_same_archive_as_the_original() {
    let mut resources = install("KOTOR_INSTALL").resources().clone();
    let place = |resources: &ke_formats::Resources, name, kind| {
        resources.find(id(name, kind)).map(|resource| resource.place().into_owned()).unwrap_or_default()
    };
    resources.mount_module(ResRef::new("m12ab").expect("short"), None).expect("undamaged");
    assert_eq!(place(&resources, "1280x1024back", ResType::TPC), "patch.erf");
    assert_eq!(place(&resources, "m12ab", ResType::ARE), "modules/m12ab.rim");
    assert_eq!(place(&resources, "k_pebo_skybox", ResType::NCS), "modules/m12ab_s.rim");
    assert_eq!(place(&resources, "acbonus", ResType::TWO_DA), "rims/global.rim");
    assert_eq!(place(&resources, "border2", ResType::TPC), "TexturePacks/swpc_tex_gui.erf");
    assert_eq!(place(&resources, "3dgui_a00001", ResType::TPC), "TexturePacks/swpc_tex_tpa.erf");
    assert_eq!(place(&resources, "actions", ResType::TWO_DA), "data/2da.bif");

    resources.mount_module(ResRef::new("tar_m02af").expect("short"), None).expect("undamaged");
    assert_eq!(place(&resources, "m02af", ResType::PTH), "modules/tar_m02af_s.rim");
    assert_eq!(place(&resources, "m02af", ResType::LYT), "data/layouts.bif");
    assert_eq!(place(&resources, "gui_click", ResType::WAV), "rims/global.rim");
    assert_eq!(place(&resources, "dr_lts02_open", ResType::WAV), "data/sounds.bif");
}

/// How many voices, sounds and songs are not found by their name. A file whose name is longer than 16 letters or has two
/// extensions can't be played by the games either.
fn unreachable_streams(install: &Install, folders: &[(&str, Stream)]) -> usize {
    let mut unreachable = 0;
    for resource in install.every_resource().expect("no archive is damaged") {
        let place = resource.place().to_lowercase();
        let Some((_, stream)) = folders.iter().find(|(folder, _)| place.starts_with(folder)) else { continue };
        let found = install.find_stream(*stream, resource.id().name);
        if found.is_none_or(|found| found.place().to_lowercase() != place) {
            let (_, file) = place.rsplit_once('/').expect("a path");
            assert_ne!(file, resource.id().to_string(), "{place} isn't found");
            unreachable += 1;
        }
    }
    unreachable
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_streams_are_found_by_name() {
    let folders = [("streamwaves/", Stream::Voice), ("streammusic/", Stream::Music), ("streamsounds/", Stream::Effect)];
    assert_eq!(unreachable_streams(&install("KOTOR_INSTALL"), &folders), 1);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_streams_are_found_by_name() {
    let folders = [("streamvoice/", Stream::Voice), ("streammusic/", Stream::Music), ("streamsounds/", Stream::Effect)];
    assert_eq!(unreachable_streams(&install("KOTOR2_INSTALL"), &folders), 4);
}
