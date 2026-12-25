//! The movies of the installed games.

use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use ke_movie::{AudioDecoder, AudioTrack, Movie, Picture, Player, VideoDecoder};

/// How many movies are decoded at the same time.
const AT_ONCE: usize = 6;

/// Game, movie, number of pictures, and a fingerprint of all their samples, for every movie of both games.
///
/// The fingerprints are those of the original: a 32-bit program opened each movie with the `binkw32.dll` of its game, with
/// the same flags as the game (0x8000000), called `BinkDoFrame` and `BinkNextFrame` for each frame, and read the planes from
/// the memory of the DLL. The handle has the number of the current buffer at byte 184, the addresses of both buffers from
/// 188 on, the width and height of the brightness in them at 204 and 208, and those of each colour at 212 and 216. Red
/// comes before blue.
///
/// FFmpeg is no judge for the pictures: see `Search::differences`.
const PICTURES: &str = include_str!("pictures.txt");

/// The movies in `folder` of the install that `variable` names, the largest first.
fn movies(variable: &str, folder: &str) -> Vec<PathBuf> {
    let install = env::var_os(variable).unwrap_or_else(|| panic!("{variable} has to name the install folder"));
    let files = fs::read_dir(Path::new(&install).join(folder)).expect("the install has a folder with movies");
    let mut movies: Vec<(u64, PathBuf)> = files
        .map(|file| file.expect("the folder can be listed"))
        .filter(|file| file.path().extension().is_some_and(|extension| extension.eq_ignore_ascii_case("bik")))
        .map(|file| (file.metadata().expect("a file has a size").len(), file.path()))
        .collect();
    movies.sort_unstable();
    movies.into_iter().rev().map(|(_, path)| path).collect()
}

/// Runs `check` on all `movies` and reports every one that fails.
fn check_all(movies: Vec<PathBuf>, check: impl Fn(&Path) -> Result<String, String> + Sync) {
    let (waiting, failures) = (Mutex::new(movies.into_iter()), Mutex::new(Vec::new()));
    thread::scope(|threads| {
        for _ in 0..AT_ONCE {
            threads.spawn(|| {
                loop {
                    let Some(movie) = waiting.lock().expect("nothing panics here").next() else { return };
                    let name = movie.file_name().unwrap_or_default().display().to_string();
                    match check(&movie) {
                        Ok(report) => println!("{name}: {report}"),
                        Err(problem) => {
                            failures.lock().expect("nothing panics here").push(format!("{name}: {problem}"))
                        }
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().expect("nothing panics here");
    assert!(failures.is_empty(), "{} movies differ:\n{}", failures.len(), failures.join("\n"));
}

/// Compares every sample of every picture with those of the original's own decoder.
fn compare_pictures(game: &str, path: &Path) -> Result<String, String> {
    // The games have a movie of the same name that isn't the same.
    let name = format!("{game} {} ", path.file_name().unwrap_or_default().display());
    let line = PICTURES.lines().find_map(|line| line.strip_prefix(&name)).ok_or("isn't in the list")?;
    let movie = Movie::open(path).map_err(|error| error.to_string())?;
    let count = movie.info().frames;
    let mut fingerprint = 0;
    decode(movie, count, |picture| {
        for plane in [&picture.y, &picture.cb, &picture.cr] {
            plane.rows().for_each(|row| add_to_fingerprint(&mut fingerprint, row));
        }
    })
    .map_err(|error| error.to_string())?;
    let found = format!("{count} {fingerprint:016x}");
    if found == line { Ok(format!("{count} pictures are equal")) } else { Err(format!("{found} is not {line}")) }
}

/// Changes with every single bit of `row`.
fn add_to_fingerprint(fingerprint: &mut u64, row: &[u8]) {
    for word in row.chunks(8) {
        let mut bytes = [0; 8];
        bytes[..word.len()].copy_from_slice(word);
        *fingerprint = (*fingerprint ^ u64::from_le_bytes(bytes)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23);
    }
}

/// Compares every sample of the sound with those that FFmpeg decodes.
///
/// They may differ by a step of 16-bit sound. FFmpeg is up to 1.9e-5 away from the exact value, mostly in the first sample
/// of a block; ours stay within 2.1e-7 (both measured against a decoder in 64 bits).
///
/// FFmpeg doesn't cut off what is louder than 16 bits. The original does that before a block goes over into the next, and
/// so do we, which makes a difference for some samples where a block starts.
fn compare_sound(path: &Path) -> Result<String, String> {
    const TOLERANCE: f32 = 1.0 / 32768.0;
    let mut movie = Movie::open(path).map_err(|error| error.to_string())?;
    let info = movie.info().clone();
    let [track] = info.audio[..] else { return Ok("no sound".into()) };
    let judge = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "2", "-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("ffmpeg has to be on the PATH: {error}"))?;
    let expected: Vec<[f32; 2]> = judge
        .stdout
        .as_chunks::<8>()
        .0
        .iter()
        .map(|both| [0, 4].map(|at| f32::from_le_bytes(both[at..at + 4].try_into().expect("four bytes"))))
        .collect();

    let samples = decode_sound(&mut movie, &track).map_err(|error| error.to_string())?;
    // A block gives this many samples, of which a fifteenth goes over from the block before.
    let block = if track.rate < 44100 { 960 } else { 1920 };
    let (mut largest, mut cut_off) = (0.0_f32, 0);
    for (at, (ours, theirs)) in samples.iter().zip(&expected).enumerate() {
        for (ours, theirs) in ours.iter().zip(theirs) {
            let difference = (ours - theirs.clamp(-1.0, 1.0)).abs();
            if difference < TOLERANCE {
                largest = largest.max(difference);
            } else if at % block < block / 15 {
                cut_off += 1;
            } else {
                return Err(format!("sample {at}: {ours} is not {theirs}"));
            }
        }
    }
    // The judge goes on to the end of the last block, the original stops with the pictures.
    let more = expected.len().checked_sub(samples.len());
    let seconds = samples.len() as f64 / f64::from(track.rate);
    let ends_with_pictures = (seconds - info.duration().as_secs_f64()).abs() * f64::from(track.rate) <= 1.0;
    let report = format!("{} samples, largest difference {largest:e}, {cut_off} after loud peaks", samples.len());
    if ends_with_pictures && more.is_some_and(|more| more < block) && cut_off * 1000 < samples.len() {
        Ok(report)
    } else {
        Err(format!("{report}, {seconds} s, the judge has {more:?} more"))
    }
}

/// The whole sound of a movie, left and right.
fn decode_sound(movie: &mut Movie<impl Read + Seek>, track: &AudioTrack) -> ke_movie::Result<Vec<[f32; 2]>> {
    let mut decoder = AudioDecoder::new(track);
    let mut samples = Vec::new();
    for number in 0..movie.info().frames {
        if let Some(packet) = movie.read(number)?.audio(0) {
            decoder.decode(&packet, &mut samples)?;
        }
    }
    Ok(samples)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn sound_of_k1_is_that_of_ffmpeg() {
    check_all(movies("KOTOR_INSTALL", "movies"), compare_sound);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn sound_of_k2_is_that_of_ffmpeg() {
    check_all(movies("KOTOR2_INSTALL", "Movies"), compare_sound);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn pictures_of_k1_are_those_of_the_original() {
    let movies = movies("KOTOR_INSTALL", "movies");
    assert_eq!(movies.len(), 61);
    check_all(movies, |path| compare_pictures("k1", path));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn pictures_of_k2_are_those_of_the_original() {
    let movies = movies("KOTOR2_INSTALL", "Movies");
    assert_eq!(movies.len(), 67);
    check_all(movies, |path| compare_pictures("k2", path));
}

/// Decodes the first `count` frames without a judge, and hands each picture to `see`. Returns the samples.
fn decode(
    mut movie: Movie<impl Read + Seek>,
    count: u32,
    mut see: impl FnMut(&Picture),
) -> ke_movie::Result<Vec<[f32; 2]>> {
    let info = movie.info().clone();
    let mut video = VideoDecoder::new(&info);
    let mut audio = info.audio.first().map(AudioDecoder::new);
    let mut before = Picture::new(info.width, info.height);
    let mut picture = before.clone();
    let mut samples = Vec::new();
    for number in 0..info.frames.min(count) {
        let frame = movie.read(number)?;
        video.decode(frame.video(), &before, &mut picture)?;
        see(&picture);
        if let (Some(decoder), Some(packet)) = (&mut audio, frame.audio(0)) {
            decoder.decode(&packet, &mut samples)?;
        }
        std::mem::swap(&mut before, &mut picture);
    }
    Ok(samples)
}

/// Changes a few bytes of the first frames or of the header, again and again. Nothing may panic, hang or use up the memory.
fn damage(path: &Path) -> Result<String, String> {
    let mut whole = fs::read(path).map_err(|error| error.to_string())?;
    // The start is enough. The index behind the header then says that the later frames are empty.
    whole.truncate(2_000_000);
    let length = whole.len() as u32;
    let number = |at: usize| u32::from_le_bytes(whole[at..at + 4].try_into().expect("four bytes"));
    let start = 44 + 12 * number(40) as usize;
    let end = start + 4 * (number(8) as usize + 1);
    for entry in whole[start..end].as_chunks_mut().0 {
        *entry = u32::from_le_bytes(*entry).min(length).to_le_bytes();
    }
    let (mut state, mut errors) = (u64::from(length), 0);
    let mut random = |below: usize| {
        state = state * 48271 % 0x7fff_ffff;
        state as usize % below
    };
    for round in 0..20 {
        let mut file = whole.clone();
        for _ in 0..=random(10) {
            let place = random(if round % 4 == 0 { 100 } else { 400_000.min(whole.len()) });
            file[place] = random(256) as u8;
        }
        let decoded = Movie::new(Cursor::new(file)).and_then(|movie| decode(movie, 12, |_| ()));
        errors += u32::from(decoded.is_err());
    }
    Ok(format!("{errors} of 20 copies were errors"))
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn damaged_copies_of_k1_do_no_harm() {
    check_all(movies("KOTOR_INSTALL", "movies"), damage);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn damaged_copies_of_k2_do_no_harm() {
    check_all(movies("KOTOR2_INSTALL", "Movies"), damage);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_hands_out_what_the_decoder_makes() {
    let path = movies("KOTOR_INSTALL", "movies").into_iter().find(|path| path.ends_with("07_2.bik"));
    let path = path.expect("K1 has this movie of three seconds");
    let open = || Movie::open(&path).expect("the movie is whole");
    let mut pictures = Vec::new();
    let samples = decode(open(), u32::MAX, |picture| pictures.push(picture.clone())).expect("the movie is whole");

    let mut player = Player::new(open()).expect("a thread starts");
    let (rate, duration) = (player.info().rate, player.info().duration());
    // To the end from the start, from the middle, from shortly before that, and from near the end.
    for start in [0, 1700, 1600, 3100].map(Duration::from_millis) {
        if !start.is_zero() {
            player.seek(start);
        }
        let mut heard = (start.as_nanos() * 44100 / 1_000_000_000) as usize;
        let mut time = start;
        while time < duration {
            let due = rate.frame_at(time) as usize;
            let since = Instant::now();
            while player.picture(time).is_none_or(|shown| shown.frame as usize != due) {
                assert!(since.elapsed() < Duration::from_secs(20), "frame {due} doesn't come");
                thread::yield_now();
            }
            let shown = player.picture(time).expect("it was there a moment ago");
            assert!(*shown.picture == pictures[due], "frame {due} after a start at {start:?}");
            let mut some = [[0.0; 2]; 1000];
            let count = player.samples(&mut some);
            assert_eq!(some[..count], samples[heard..heard + count], "sample {heard} after a start at {start:?}");
            heard += count;
            time += Duration::from_millis(16);
        }
        assert!(player.take_error().is_none());
    }
}
