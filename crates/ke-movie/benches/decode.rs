//! How long the frames of a movie take: `cargo bench -p ke-movie -- <movie>...`.

use std::hint::black_box;
use std::io::Cursor;
use std::time::{Duration, Instant};

use ke_movie::{AudioDecoder, Movie, Picture, VideoDecoder};

/// How often each frame is decoded. Its fastest time counts, because others share the machine.
const ROUNDS: usize = 5;

fn main() {
    println!("milliseconds a frame: pictures (mean, median, 99 of 100, longest), sound (mean); movie");
    for path in std::env::args().skip(1).filter(|argument| !argument.starts_with("--")) {
        let file = std::fs::read(&path).expect("the movie can be read");
        let mut movie = Movie::new(Cursor::new(file)).expect("a movie of the games");
        let info = movie.info().clone();
        let mut pictures = vec![Duration::MAX; info.frames as usize];
        let mut sound = Duration::MAX;
        for _ in 0..ROUNDS {
            let mut video = VideoDecoder::new(&info);
            let mut audio = info.audio.first().map(AudioDecoder::new);
            let mut before = Picture::new(info.width, info.height);
            let mut picture = before.clone();
            let mut samples = Vec::new();
            let mut sound_now = Duration::ZERO;
            for (number, fastest) in pictures.iter_mut().enumerate() {
                let frame = movie.read(number as u32).expect("a whole frame");
                let start = Instant::now();
                video.decode(frame.video(), &before, &mut picture).expect("a whole picture");
                *fastest = start.elapsed().min(*fastest);
                std::mem::swap(&mut before, &mut picture);
                if let (Some(decoder), Some(packet)) = (&mut audio, frame.audio(0)) {
                    samples.clear();
                    let start = Instant::now();
                    decoder.decode(&packet, &mut samples).expect("a whole packet");
                    sound_now += start.elapsed();
                }
            }
            black_box((&before, &samples));
            sound = sound.min(sound_now);
        }
        let count = pictures.len();
        let mean = pictures.iter().sum::<Duration>() / count as u32;
        pictures.sort_unstable();
        let times = [mean, pictures[count / 2], pictures[count * 99 / 100], pictures[count - 1], sound / count as u32];
        let times = times.map(|time| format!("{:7.3}", time.as_secs_f64() * 1000.0));
        println!("{}  {path} ({} x {}, {count} frames)", times.join(" "), info.width, info.height);
    }
}
