//! The movies of the installed games.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::{env, fs, thread};

use ke_movie::{AudioDecoder, Movie, Picture, Plane, VideoDecoder};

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
