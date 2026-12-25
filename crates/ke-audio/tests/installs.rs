//! Every sound of both games can be opened and decoded, and what their tables name exists.

use std::path::PathBuf;

use ke_audio::{Decoder, Library, SoundFile, SoundInfo, Tables};
use ke_formats::{Install, ResType, Resource, Stream};

fn install(variable: &str) -> Install {
    let folder = std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set"));
    Install::open(PathBuf::from(folder)).expect("an install")
}

/// Every sound in the archives and folders of a game.
fn sounds(install: &Install) -> Vec<Resource> {
    let mut sounds = install.every_resource().expect("whole archives");
    sounds.retain(|resource| [ResType::WAV, ResType::MP3].contains(&resource.id().kind));
    sounds
}

/// Runs `check` on every sound, on as many threads as the machine has, and returns what went wrong.
fn check_all(sounds: &[Resource], check: impl Fn(Vec<u8>) -> Result<(), String> + Sync) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let check = &check;
    std::thread::scope(|scope| {
        let parts: Vec<_> = sounds
            .chunks(sounds.len().div_ceil(threads))
            .map(|part| {
                scope.spawn(move || {
                    let checked = part.iter().map(|sound| {
                        let bytes = sound.read().map_err(|error| error.to_string())?;
                        check(bytes).map_err(|problem| format!("{} in {}: {problem}", sound.id(), sound.place()))
                    });
                    checked.filter_map(Result::err).collect::<Vec<String>>()
                })
            })
            .collect();
        parts.into_iter().flat_map(|part| part.join().expect("no check panics")).collect()
    })
}

fn decode(bytes: Vec<u8>) -> Result<(), String> {
    let info = SoundInfo::read(&bytes).map_err(|error| error.to_string())?;
    let mut decoder = Decoder::new(bytes).map_err(|error| error.to_string())?;
    let (mut count, mut loudest) = (0, 0.0_f32);
    let mut part = [[0.0; 2]; 4096];
    loop {
        let frames = decoder.read(&mut part);
        count += frames as u64;
        loudest = part[..frames].as_flattened().iter().fold(loudest, |loudest, sample| loudest.max(sample.abs()));
        if frames < part.len() {
            break;
        }
    }
    if count != info.frames {
        return Err(format!("{count} frames instead of {}", info.frames));
    }
    // An encoder may go a little over the range, but a mistake in decoding goes far over it.
    if loudest > 1.7 { Err(format!("a sample of {loudest}")) } else { Ok(()) }
}

fn decode_every_sound(variable: &str, count: usize) {
    let sounds = sounds(&install(variable));
    let problems = check_all(&sounds, decode);
    assert!(problems.is_empty(), "{} of {} sounds:\n{}", problems.len(), sounds.len(), problems.join("\n"));
    assert_eq!(sounds.len(), count);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_sound_of_the_first_game_decodes_to_its_length() {
    decode_every_sound("KOTOR_INSTALL", 17_191);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_sound_of_the_second_game_decodes_to_its_length() {
    decode_every_sound("KOTOR2_INSTALL", 20_353);
}

/// The names in the tables of a game that no file has.
fn missing(variable: &str) -> Vec<String> {
    let install = install(variable);
    let tables = Tables::read(install.resources(), install.game(), &install.talk_table().expect("a talk table"));
    let files = tables.expect("the tables").files();
    let library = install.resources();
    let is_missing = |file: &SoundFile| {
        // K2 looks for stingers in two folders.
        let other = SoundFile { stream: file.stream.map(|_| Stream::Effect), ..*file };
        [*file, other].into_iter().all(|file| library.sound(file).expect("it can be read").is_none())
    };
    let mut missing: Vec<String> = files.iter().filter(|file| is_missing(file)).map(|f| f.name.to_string()).collect();
    missing.sort_unstable();
    missing.dedup();
    missing
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_first_game_has_almost_all_files_that_its_tables_name() {
    // The voices of two player characters were never shipped, and some of creatures weren't either.
    let missing = missing("KOTOR_INSTALL");
    assert_eq!(missing.len(), 70, "{missing:?}");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_second_game_has_almost_all_files_that_its_tables_name() {
    let missing = missing("KOTOR2_INSTALL");
    assert_eq!(missing.len(), 9, "{missing:?}");
}
