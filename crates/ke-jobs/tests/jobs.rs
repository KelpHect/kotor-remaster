//! What the rest of the engine relies on when it hands out work.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ke_jobs::{Background, Requests, Workers, promptly, quietly};

/// Long enough for any machine; only a failing test waits for it.
const SOON: Duration = Duration::from_secs(300);

/// Miri runs the same tests, some thousand times slower.
const fn many(count: usize) -> usize {
    if cfg!(miri) { count / 100 } else { count }
}

fn workers(threads: usize) -> Workers {
    Workers::new(threads).expect("threads start")
}

fn background(threads: usize) -> Background {
    Background::new(threads).expect("threads start")
}

#[test]
fn results_come_in_the_order_of_the_items() {
    for threads in [0, 1, 4] {
        let items: Vec<usize> = (0..many(10_000)).collect();
        let squares = workers(threads).map(&items, |item| item * item);
        assert!(squares.iter().enumerate().all(|(i, square)| *square == i * i), "{threads} threads");
        assert_eq!(squares.len(), items.len());
    }
}

#[test]
fn tasks_of_a_scope_change_what_they_borrow_before_it_returns() {
    for threads in [0, 3] {
        let mut numbers = vec![0_u32; 1000];
        let mut title = String::new();
        let from_body = workers(threads).scope(|scope| {
            for (i, chunk) in numbers.chunks_mut(100).enumerate() {
                scope.spawn(move || chunk.fill(i as u32));
            }
            scope.spawn(|| title.push_str("done"));
            7
        });
        assert_eq!((from_body, title.as_str()), (7, "done"));
        assert!(numbers.iter().enumerate().all(|(i, n)| *n as usize == i / 100), "{threads} threads");
    }
}

/// Also notices a worker that was forgotten asleep: some round would then wait for its task in vain.
#[test]
fn tasks_run_beside_the_body_that_hands_them_out() {
    for threads in [1, 3] {
        let workers = workers(threads);
        for round in 0..many(5000) {
            let (tell, told) = mpsc::channel();
            workers.scope(|scope| {
                scope.spawn(move || tell.send(()).expect("the body listens"));
                told.recv_timeout(SOON).unwrap_or_else(|_| panic!("round {round}: the task waits for the body"));
            });
        }
    }
}

#[test]
fn a_loop_can_start_another_loop() {
    let workers = workers(2);
    let mut rows = vec![vec![1_u32; 50]; 20];
    workers.for_each(&mut rows, |row| workers.for_each(row, |n| *n += 1));
    assert!(rows.iter().flatten().all(|n| *n == 2));
}

#[test]
fn a_panic_in_the_work_reaches_the_caller_and_the_workers_go_on() {
    let workers = workers(2);
    let thrown = |work: &dyn Fn()| {
        let panic = catch_unwind(AssertUnwindSafe(work)).expect_err("the panic comes through");
        *panic.downcast::<u32>().expect("a number was thrown")
    };
    for bad in [0, 7, 19] {
        let in_loop = thrown(&|| {
            let mut items: Vec<u32> = (0..20).collect();
            workers.for_each(&mut items, |item| {
                if *item == bad {
                    resume_unwind(Box::new(bad))
                }
            });
        });
        assert_eq!(in_loop, bad);
    }
    assert_eq!(thrown(&|| workers.scope(|scope| scope.spawn(|| resume_unwind(Box::new(5_u32))))), 5, "in a task");
    assert_eq!(thrown(&|| workers.scope(|_| resume_unwind(Box::new(6_u32)))), 6, "in the body");
    assert_eq!(workers.map(&[1, 2, 3], |n| n * 2), [2, 4, 6]);
}

/// Several threads hand out loops, loops in loops, tasks and panics to the same few workers, over and over.
#[test]
fn every_piece_is_done_exactly_once_under_load() {
    let workers = workers(3);
    let expected_panics = AtomicU32::new(0);
    std::thread::scope(|threads| {
        for owner in 0..4_usize {
            let (workers, expected_panics) = (&workers, &expected_panics);
            threads.spawn(move || {
                for round in 0..many(3000).max(20) {
                    let mut counts = vec![0_u32; 1 + (round * 7 + owner) % 97];
                    workers.for_each(&mut counts, |count| *count += 1);
                    assert!(counts.iter().all(|count| *count == 1), "owner {owner}, round {round}: {counts:?}");

                    let done = AtomicU32::new(0);
                    let tasks = (round % 9) as u32;
                    workers.scope(|scope| {
                        for _ in 0..tasks {
                            scope.spawn(|| {
                                let nested = workers.map(&[1, 2, 3], |n| n + 1);
                                done.fetch_add(nested.iter().sum::<u32>(), Ordering::Relaxed);
                            });
                        }
                    });
                    assert_eq!(done.load(Ordering::Relaxed), tasks * 9);

                    if round % 16 == owner {
                        let bad = catch_unwind(AssertUnwindSafe(|| {
                            workers.for_each(&mut counts, |count| resume_unwind(Box::new(*count)));
                        }));
                        assert_eq!(bad.expect_err("the panic comes through").downcast_ref(), Some(&1_u32));
                        expected_panics.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert!(expected_panics.load(Ordering::Relaxed) > 0);
}

/// The first request is held back until the third runs, so the second is certainly finished when the test looks.
#[test]
fn a_finished_request_waits_for_the_ones_before_it() {
    let (release, held) = mpsc::channel::<()>();
    let (tell, third_runs) = mpsc::channel::<()>();
    let mut requests = background(2).requests();
    requests.ask(move || held.recv().map(|()| "first").expect("the test lets go"));
    requests.ask(|| "second");
    requests.ask(move || tell.send(()).map(|()| "third").expect("the test listens"));
    third_runs.recv_timeout(SOON).expect("the third request runs beside the first");
    assert_eq!(requests.take_ready(), None, "the second is done, but the first is not");
    assert_eq!(requests.len(), 3);
    release.send(()).expect("the first request still waits");
    assert_eq!(requests.wait(), Some("first"));
    assert_eq!(requests.take_ready(), Some("second"));
    assert_eq!(requests.wait(), Some("third"));
    assert_eq!(requests.wait(), None);
    assert!(requests.is_empty());
}

#[test]
fn dropped_requests_do_not_run() {
    let threads = background(1);
    let (release, held) = mpsc::channel::<()>();
    let (tell, first_runs) = mpsc::channel::<()>();
    let ran = Arc::new(AtomicBool::new(false));
    let mut unwanted: Requests<()> = threads.requests();
    unwanted.ask(move || {
        tell.send(()).expect("the test listens");
        held.recv().expect("the test lets go");
    });
    unwanted.ask({
        let ran = ran.clone();
        move || ran.store(true, Ordering::Relaxed)
    });
    first_runs.recv_timeout(SOON).expect("the first request runs");
    drop(unwanted);
    release.send(()).expect("the first request still waits");
    // The one thread takes requests in order, so when it gets here it has passed the dropped one.
    let mut later = threads.requests();
    later.ask(|| ());
    later.wait();
    assert!(!ran.load(Ordering::Relaxed));
}

#[test]
#[should_panic(expected = "a damaged file")]
fn a_panic_in_the_background_reaches_whoever_takes_the_result() {
    let mut requests: Requests<()> = background(1).requests();
    requests.ask(|| panic!("a damaged file"));
    requests.wait();
}

/// The work holds the last clone of its own threads. Waiting for themselves would never end.
#[test]
fn the_threads_can_end_with_their_own_work() {
    let threads = background(2);
    let (tell, told) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let mut requests = threads.requests();
    let last = threads.clone();
    requests.ask(move || {
        tell.send("started").expect("the test listens");
        held.recv().expect("the test lets go");
        drop(last);
        tell.send("ended").expect("the test listens");
    });
    assert_eq!(told.recv_timeout(SOON), Ok("started"));
    drop((requests, threads));
    release.send(()).expect("the work still waits");
    assert_eq!(told.recv_timeout(SOON), Ok("ended"));
}

#[cfg(not(miri))]
#[test]
fn the_frame_goes_before_the_background_unless_that_hurries() {
    // SAFETY: these are the signatures in the Windows headers, and neither function touches memory of the caller.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn GetCurrentThread() -> *mut std::ffi::c_void;
        safe fn GetThreadPriority(thread: *mut std::ffi::c_void) -> i32;
    }
    let priority = || GetThreadPriority(GetCurrentThread());
    let threads = background(1);
    let mut requests = threads.requests();
    let mut theirs = || {
        requests.ask(priority);
        requests.wait()
    };
    assert_eq!((theirs(), priority()), (Some(-1), 0));
    // Somebody waits for them.
    threads.hurry();
    assert_eq!(theirs(), Some(0));
    threads.step_back();
    assert_eq!(theirs(), Some(-1));

    let mut requests = threads.requests();
    requests.ask(move || [quietly(priority), priority(), promptly(priority), priority()]);
    assert_eq!(requests.wait(), Some([-2, -1, 2, -1]));
    let mut requests = threads.requests();
    // Whoever is in a hurry doesn't wait for such work, and it doesn't take the priority back.
    let hurrying = threads.clone();
    let meanwhile = move || {
        hurrying.hurry();
        priority()
    };
    requests.ask(move || (quietly(meanwhile), priority()));
    assert_eq!(requests.wait(), Some((0, 0)));
}
