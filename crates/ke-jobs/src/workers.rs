use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crate::hardware_threads;
use crate::team::{Team, Work};

const UNPOISONED: &str = "nothing panics while the next piece is taken";

/// Threads that share the work of a frame.
///
/// Whoever hands out work takes part in it, and every function returns when all of the work is done, so it may borrow from
/// the caller. A panic in it reaches the caller. Work may hand out more work through the same `Workers`.
#[derive(Debug)]
pub struct Workers {
    team: Arc<Team>,
    threads: Vec<JoinHandle<()>>,
}

/// Hands out tasks inside [`Workers::scope`].
#[derive(Debug)]
pub struct Scope<'a, 'env> {
    team: &'a Team,
    tasks: &'a Tasks<'env>,
}

impl Workers {
    /// Starts `threads` threads. With none, the caller does everything itself, one piece after the other.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses to start a thread.
    pub fn new(threads: usize) -> io::Result<Self> {
        let mut this = Self { team: Arc::default(), threads: Vec::with_capacity(threads) };
        for index in 0..threads {
            let team = this.team.clone();
            this.threads.push(thread::Builder::new().name(format!("worker {index}")).spawn(move || team.help())?);
        }
        Ok(this)
    }

    /// Starts as many threads as the machine runs at once, less two: the game's and the renderer's own threads take part in
    /// the work they hand out.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses to start a thread.
    pub fn for_this_machine() -> io::Result<Self> {
        Self::new(hardware_threads().saturating_sub(2))
    }

    /// How many threads can be at one piece of work, the caller's included.
    pub fn width(&self) -> usize {
        self.threads.len() + 1
    }

    /// Runs `work` once on every item. Doesn't allocate.
    pub fn for_each<T: Send>(&self, items: &mut [T], work: impl Fn(&mut T) + Sync) {
        let helpers = self.threads.len().min(items.len().saturating_sub(1));
        if helpers == 0 {
            return items.iter_mut().for_each(work);
        }
        let shared = Loop::new(items, work, 4 * (helpers + 1));
        self.team.share(&shared, helpers, || shared.take_part());
    }

    /// Computes one result per item, in the order of the items.
    pub fn map<T: Sync, R: Send>(&self, items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
        let mut slots: Vec<(&T, Option<R>)> = items.iter().map(|item| (item, None)).collect();
        self.for_each(&mut slots, |(item, result)| *result = Some(work(item)));
        slots.into_iter().map(|(_, result)| result.expect("the loop filled every slot")).collect()
    }

    /// Runs tasks of different kinds side by side.
    ///
    /// `body` runs on the calling thread, hands out the tasks and may do work of its own meanwhile. A task starts as soon as
    /// a worker is free, or on the calling thread after `body`.
    ///
    /// Tasks can't borrow what `body` itself owns, because that may be gone before they run:
    ///
    /// ```compile_fail,E0373
    /// let workers = ke_jobs::Workers::new(1).expect("a thread starts");
    /// workers.scope(|scope| {
    ///     let text = String::from("gone too soon");
    ///     scope.spawn(|| println!("{text}"));
    /// });
    /// ```
    pub fn scope<'env, R>(&self, body: impl FnOnce(&Scope<'_, 'env>) -> R) -> R {
        let tasks = Tasks(Mutex::default());
        self.team.share(&tasks, 0, || {
            let result = body(&Scope { team: &self.team, tasks: &tasks });
            tasks.take_part();
            result
        })
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.team.dismiss();
        for thread in self.threads.drain(..) {
            // A worker catches every panic of the work, so it has none of its own to report.
            let _ = thread.join();
        }
    }
}

impl<'env> Scope<'_, 'env> {
    /// Hands out a task.
    pub fn spawn(&self, task: impl FnOnce() + Send + 'env) {
        self.tasks.0.lock().expect(UNPOISONED).push_back(Box::new(task));
        self.team.call_one();
    }
}

/// Most pieces a loop is cut into. Enough to share uneven work evenly among the threads of any machine.
const PIECES: usize = 128;

/// A loop over a slice, cut into pieces that threads take one at a time.
struct Loop<'a, T, F> {
    pieces: [Mutex<&'a mut [T]>; PIECES],
    count: usize,
    next: AtomicUsize,
    work: F,
}

impl<'a, T, F> Loop<'a, T, F> {
    fn new(items: &'a mut [T], work: F, pieces: usize) -> Self {
        let size = items.len().div_ceil(pieces.min(PIECES)).max(1);
        let count = items.len().div_ceil(size);
        let mut rest = items.chunks_mut(size);
        let pieces = std::array::from_fn(|_| Mutex::new(rest.next().unwrap_or_default()));
        Self { pieces, count, next: AtomicUsize::new(0), work }
    }
}

impl<T: Send, F: Fn(&mut T) + Sync> Work for Loop<'_, T, F> {
    fn take_part(&self) {
        while let Some(piece) = self.pieces[..self.count].get(self.next.fetch_add(1, Ordering::Relaxed)) {
            // Only this thread got the number of the piece, so the lock is always free.
            let items = std::mem::take(&mut *piece.lock().expect(UNPOISONED));
            items.iter_mut().for_each(&self.work);
        }
    }

    fn is_used_up(&self) -> bool {
        self.next.load(Ordering::Relaxed) >= self.count
    }
}

type Task<'env> = Box<dyn FnOnce() + Send + 'env>;

/// The tasks of a scope that haven't started. The lock also keeps `'env` from shrinking to something that ends inside the
/// scope.
struct Tasks<'env>(Mutex<VecDeque<Task<'env>>>);

impl<'env> Tasks<'env> {
    fn next(&self) -> Option<Task<'env>> {
        self.0.lock().expect(UNPOISONED).pop_front()
    }
}

impl Work for Tasks<'_> {
    fn take_part(&self) {
        while let Some(task) = self.next() {
            task();
        }
    }

    fn is_used_up(&self) -> bool {
        self.0.lock().expect(UNPOISONED).is_empty()
    }
}

impl std::fmt::Debug for Tasks<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tasks")
    }
}
