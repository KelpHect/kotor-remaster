//! Every sound of both games can be opened and decoded.

use std::fs;
use std::path::{Path, PathBuf};

use ke_audio::{Decoder, SoundInfo};

/// All files below the folders of the install whose names begin with "stream".
fn streams(install: &Path) -> Vec<PathBuf> {
    let mut open = vec![install.to_owned()];
    let mut files = Vec::new();
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(&folder).expect("the folder can be read") {
            let path = entry.expect("the entry can be read").path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if path.is_dir() {
                if folder != install || name.starts_with("stream") {
                    open.push(path);
                }
            } else if folder != install {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Runs `check` on every file, on as many threads as the machine has, and returns what went wrong.
fn check_all(files: &[PathBuf], check: impl Fn(Vec<u8>) -> Result<(), String> + Sync) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let check = &check;
    std::thread::scope(|scope| {
        let parts: Vec<_> = files
            .chunks(files.len().div_ceil(threads))
            .map(|part| {
                scope.spawn(move || {
                    let checked = part.iter().map(|path| {
                        let bytes = fs::read(path).map_err(|error| error.to_string())?;
                        check(bytes).map_err(|problem| format!("{}: {problem}", path.display()))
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

fn check_install(variable: &str, at_least: usize) {
    let install = std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set"));
    let files = streams(Path::new(&install));
    assert!(files.len() >= at_least, "only {} files", files.len());
    let problems = check_all(&files, decode);
    assert!(problems.is_empty(), "{} of {} files:\n{}", problems.len(), files.len(), problems.join("\n"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_stream_of_the_first_game_decodes_to_its_length() {
    check_install("KOTOR_INSTALL", 14_800);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_stream_of_the_second_game_decodes_to_its_length() {
    check_install("KOTOR2_INSTALL", 18_000);
}
