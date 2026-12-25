//! What handing out work costs: `cargo bench -p ke-jobs`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use ke_jobs::Workers;

/// The median time of one call, in microseconds.
fn median(mut call: impl FnMut()) -> f64 {
    let mut times: Vec<Duration> = (0..2001)
        .map(|_| {
            let start = Instant::now();
            call();
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    times[times.len() / 2].as_secs_f64() * 1e6
}

/// Keeps the processor busy for about this many microseconds.
fn spin(micros: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_micros(micros) {
        std::hint::spin_loop();
    }
}

fn main() {
    println!("microseconds, median of 2001 calls");
    println!("threads | loop of 16 empty | per empty task of 64 | 10000 small items | 64 items of 20 us, ideal");
    for threads in [0, 3, 7, 15, 22] {
        let workers = Workers::new(threads).expect("threads start");
        let mut few = [0_u32; 16];
        let empty_loop = median(|| workers.for_each(&mut few, |item| *item = black_box(*item)));
        let empty_task = median(|| {
            workers.scope(|scope| {
                for _ in 0..64 {
                    scope.spawn(|| ());
                }
            });
        }) / 64.0;
        let mut numbers = vec![1.0_f32; 10_000];
        let small = median(|| workers.for_each(&mut numbers, |n| *n = black_box(*n).sin()));
        let mut parts = [0_u8; 64];
        let large = median(|| workers.for_each(&mut parts, |_| spin(20)));
        let ideal = 64_usize.div_ceil(workers.width()) as f64 * 20.0;
        println!("{threads:7} | {empty_loop:16.2} | {empty_task:20.3} | {small:17.1} | {large:16.0}, {ideal:5.0}");
    }
}
