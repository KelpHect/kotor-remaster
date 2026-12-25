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
    println!("        | loop of   | empty task, | 16 tasks of | 10000 small | 64 items of");
    println!("threads | 16 empty  | one of 64   | 50, ideal   | items       | 20, ideal");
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
        let real_tasks = median(|| {
            workers.scope(|scope| {
                for _ in 0..16 {
                    scope.spawn(|| spin(50));
                }
            });
        });
        let tasks_ideal = 16_usize.div_ceil(workers.width()) as f64 * 50.0;
        let mut numbers = vec![1.0_f32; 10_000];
        let small = median(|| workers.for_each(&mut numbers, |n| *n = black_box(*n).sin()));
        let mut parts = [0_u8; 64];
        let large = median(|| workers.for_each(&mut parts, |_| spin(20)));
        let ideal = 64_usize.div_ceil(workers.width()) as f64 * 20.0;
        println!(
            "{threads:7} | {empty_loop:9.2} | {empty_task:11.3} | {real_tasks:5.0}, {tasks_ideal:4.0} | {small:11.1} | \
             {large:5.0}, {ideal:4.0}"
        );
    }
}
