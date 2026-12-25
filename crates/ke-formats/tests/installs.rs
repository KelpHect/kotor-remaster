//! Reads both installed games.

use std::{env, fs, thread};

use ke_formats::gff::Gender;
use ke_formats::{
    Archive, ArchiveKind, ArchiveWriter, Checkup, Game, Install, Language, ResId, ResRef, ResType, Resource, RimLayout,
    Sha256, Stream,
};

fn install(variable: &str) -> Install {
    Install::open(env::var(variable).expect("the variable names the folder of the game")).expect("the install is whole")
}

fn id(name: &str, kind: ResType) -> ResId {
    ResId::new(ResRef::new(name).expect("short"), kind)
}

/// A hash over the place, name, size and hash of every resource in the archives of an install, and how many there are.
///
/// The values the tests expect come from the archive reader in `tools/resources`, which has no code in common with ours.
/// Each resource gives the line `place<TAB>name.type number<TAB>size<TAB>SHA-256`; the lines are sorted and hashed.
fn digest(install: &Install) -> (usize, String) {
    let mut resources = install.every_resource().expect("no archive is damaged");
    let archives = ["bif", "erf", "mod", "rim"];
    resources.retain(|resource| archives.iter().any(|kind| resource.place().to_lowercase().ends_with(kind)));
    let line = |resource: &Resource| {
        let bytes = resource.read().expect("readable");
        assert_eq!(bytes.len() as u64, resource.size(), "{} in {}", resource.id(), resource.place());
        let (id, place) = (resource.id(), resource.place().to_lowercase());
        format!("{place}\t{}.{}\t{}\t{}\n", id.name, id.kind.0, bytes.len(), Sha256::of(&bytes))
    };
    let mut lines = thread::scope(|scope| {
        let parts = resources.chunks(resources.len().div_ceil(6));
        let threads: Vec<_> =
            parts.map(|part| scope.spawn(move || part.iter().map(line).collect::<Vec<_>>())).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("every resource is readable")).collect::<Vec<_>>()
    });
    lines.sort_unstable();
    (lines.len(), Sha256::of(lines.concat().as_bytes()).to_string())
}

/// The same for the lines of the talk table that are in use: `number<TAB>text<TAB>sound<TAB>bits of the length`.
fn talk_table_digest(install: &Install) -> (usize, String) {
    let table = install.talk_table().expect("undamaged");
    let mut lines = Vec::new();
    for number in 0..table.len() as u32 {
        if let Some(line) = table.line(number, Gender::Male) {
            let sound = line.sound.unwrap_or_default();
            lines.push(format!("{number}\t{}\t{sound}\t{:08x}\n", line.text, line.seconds.to_bits()));
        }
    }
    (lines.len(), Sha256::of(lines.concat().as_bytes()).to_string())
}

/// The resources of an archive, ready to be written again.
fn taken_apart(archive: &Archive) -> ArchiveWriter {
    let mut writer = ArchiveWriter::new();
    for entry in archive.entries() {
        writer.add(entry.name, entry.id.kind, &archive.read(entry).expect("readable"));
    }
    writer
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
            let writer = taken_apart(&archive);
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
fn k1_reads_every_resource_as_the_python_tools_do() {
    let install = install("KOTOR_INSTALL");
    assert_eq!(install.game(), Game::K1);
    let expected = "a79121db8c1225a8ff2daa0aba0593024a372e57506a2731f5c8b6625311b60d";
    assert_eq!(digest(&install), (78_103, expected.into()));
    let expected = "863c5095b6098c9013e242e9a1d1a67fa3577f7760d0b67708ec0deb5544c245";
    assert_eq!(talk_table_digest(&install), (48_958, expected.into()));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_reads_every_resource_as_the_python_tools_do() {
    let install = install("KOTOR2_INSTALL");
    assert_eq!(install.game(), Game::K2);
    let expected = "7af986e2cddea661d3f8ad0437e2ea735c6d91b8c4474bbb3e09d6bbb34a23fc";
    assert_eq!(digest(&install), (68_462, expected.into()));
    let expected = "04ea65bae2d726a279ff5b80148ed90042a7e0216ae517e0f6f92d2e901639c7";
    assert_eq!(talk_table_digest(&install), (74_552, expected.into()));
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

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_passes_a_checkup() {
    let checkup = Checkup::of(env::var("KOTOR_INSTALL").expect("the variable names the folder of the game"));
    assert!(checkup.is_whole() && checkup.findings.is_empty(), "{checkup}");
    assert_eq!((checkup.game, checkup.version), (Some(Game::K1), Some("1.0.3")));
    assert_eq!(checkup.language, Some(Language::ENGLISH));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_passes_a_checkup() {
    let checkup = Checkup::of(env::var("KOTOR2_INSTALL").expect("the variable names the folder of the game"));
    assert!(checkup.is_whole() && checkup.findings.is_empty(), "{checkup}");
    assert_eq!((checkup.game, checkup.version), (Some(Game::K2), Some("1.0.2")));
    assert_eq!(checkup.language, Some(Language::ENGLISH));
}

/// KOTOR_SAVES names a folder with saves that the original wrote.
#[test]
#[ignore = "needs KOTOR_SAVES"]
fn saves_of_the_original_are_written_back_byte_for_byte() {
    let Some(saves) = env::var_os("KOTOR_SAVES") else {
        eprintln!("KOTOR_SAVES isn't set, no saves were read");
        return;
    };
    let mut modules = 0;
    for save in fs::read_dir(saves).expect("the folder is there") {
        let path = save.expect("readable").path().join("SAVEGAME.sav");
        let save = Archive::open(&path).expect("undamaged");
        let written = taken_apart(&save).into_erf(save.kind(), save.stamp());
        assert!(written == fs::read(&path).expect("readable"), "{} is written differently", path.display());
        // The state of every module the player has seen is an archive in the archive.
        for entry in save.entries().iter().filter(|entry| entry.id.kind == ResType::SAV) {
            let module = save.open_inner(entry).expect("undamaged");
            let written = taken_apart(&module).into_erf(module.kind(), module.stamp());
            assert!(written == save.read(entry).expect("readable"), "{} in {}", entry.name, path.display());
            modules += 1;
        }
    }
    assert!(modules > 0, "the saves hold no module");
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

#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn every_module_of_both_games_is_listed_once() {
    for (variable, count, first, last) in
        [("KOTOR_INSTALL", 117, "danm13", "unk_m44ac"), ("KOTOR2_INSTALL", 82, "001ebo", "950cor")]
    {
        let modules = install(variable).modules().expect("the folder can be listed");
        let ends = [modules.first(), modules.last()].map(|name| name.map(ResRef::as_str));
        assert_eq!((modules.len(), ends), (count, [Some(first), Some(last)]), "{variable}");
    }
}
