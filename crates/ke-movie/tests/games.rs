//! The movies of the installed games.

use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use ke_movie::{AudioDecoder, Movie, Picture, Plane, Player, VideoDecoder};

/// How many movies are decoded at the same time. Each has a judge running beside it.
const AT_ONCE: usize = 6;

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

/// Compares every sample of every picture with those that FFmpeg decodes.
fn compare_pictures(path: &Path) -> Result<String, String> {
    let mut judge = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv420p", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("ffmpeg has to be on the PATH: {error}"))?;
    let mut expected = judge.stdout.take().expect("the output was redirected");

    let mut movie = Movie::open(path).map_err(|error| error.to_string())?;
    let info = movie.info().clone();
    let mut decoder = VideoDecoder::new(&info);
    let mut before = Picture::new(info.width, info.height);
    let mut picture = before.clone();
    let mut row = Vec::new();
    for number in 0..info.frames {
        let frame = movie.read(number).map_err(|error| format!("frame {number}: {error}"))?;
        decoder.decode(frame.video(), &before, &mut picture).map_err(|error| format!("frame {number}: {error}"))?;
        for (name, plane) in [("y", &picture.y), ("cb", &picture.cb), ("cr", &picture.cr)] {
            row.resize(plane.width(), 0);
            for (y, samples) in Plane::rows(plane).enumerate() {
                expected.read_exact(&mut row).map_err(|error| format!("frame {number} of the judge: {error}"))?;
                if let Some(x) = samples.iter().zip(&row).position(|(ours, theirs)| ours != theirs) {
                    let _ = judge.kill();
                    return Err(format!("frame {number}, {name} at {x}, {y}: {} is not {}", samples[x], row[x]));
                }
            }
        }
        std::mem::swap(&mut before, &mut picture);
    }
    let rest = expected.read(&mut row).map_err(|error| error.to_string())?;
    let ended = judge.wait().map_err(|error| error.to_string())?;
    if rest != 0 || !ended.success() {
        return Err(format!("the judge has more pictures, or failed: {ended}"));
    }
    Ok(format!("{} pictures are equal", info.frames))
}

/// Compares every sample of the sound with those that FFmpeg decodes.
///
/// They may differ by a step of 16-bit sound. FFmpeg is up to 1.9e-5 away from the exact value, mostly in the first sample
/// of a block; ours stay within 2.1e-7 (both measured against a decoder in 64 bits).
fn compare_sound(path: &Path) -> Result<String, String> {
    const TOLERANCE: f32 = 1.0 / 32768.0;
    let mut movie = Movie::open(path).map_err(|error| error.to_string())?;
    let info = movie.info().clone();
    let [track] = info.audio[..] else { return Ok("no sound".into()) };
    let judge = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("ffmpeg has to be on the PATH: {error}"))?;
    let expected: Vec<f32> = judge.stdout.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();

    let mut decoder = AudioDecoder::new(&track);
    let mut samples = Vec::new();
    for number in 0..info.frames {
        let frame = movie.read(number).map_err(|error| format!("frame {number}: {error}"))?;
        if let Some(packet) = frame.audio(0) {
            decoder.decode(&packet, &mut samples).map_err(|error| format!("frame {number}: {error}"))?;
        }
    }
    // The judge goes on to the end of the last block, the original stops with the pictures.
    let more = expected.len().checked_sub(samples.len());
    let samples = samples.as_flattened();
    let largest = samples.iter().zip(&expected).map(|(ours, theirs)| (ours - theirs).abs()).fold(0.0, f32::max);
    let seconds = samples.len() as f64 / track.channels as f64 / f64::from(track.rate);
    let report = format!("{} samples, {seconds} s, largest difference {largest:e}", samples.len());
    let ends_with_pictures = (seconds - info.duration().as_secs_f64()).abs() * f64::from(track.rate) <= 1.0;
    let is_equal = largest < TOLERANCE && more.is_some_and(|more| more < 1920 * track.channels);
    if is_equal && ends_with_pictures { Ok(report) } else { Err(format!("{report}, the judge has {more:?} more")) }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn sound_of_k1_is_that_of_the_judge() {
    check_all(movies("KOTOR_INSTALL", "movies"), compare_sound);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn sound_of_k2_is_that_of_the_judge() {
    check_all(movies("KOTOR2_INSTALL", "Movies"), compare_sound);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn pictures_of_k1_are_those_of_the_judge() {
    check_all(movies("KOTOR_INSTALL", "movies"), compare_pictures);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn pictures_of_k2_are_those_of_the_judge() {
    check_all(movies("KOTOR2_INSTALL", "Movies"), compare_pictures);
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
