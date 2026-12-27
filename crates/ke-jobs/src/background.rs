use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use crate::hardware_threads;

const UNPOISONED: &str = "the work runs outside the lock";

/// Threads that load while the game runs. Clones share them.
///
/// Windows runs them only on processors that no thread of the frame wants. The threads end with the last clone, which waits
/// for the work they are at.
#[derive(Clone, Debug)]
pub struct Background(Arc<Threads>);

#[derive(Debug)]
struct Threads {
    queue: Arc<Queue>,
    handles: Vec<JoinHandle<()>>,
}

#[derive(Debug, Default)]
struct Queue {
    state: Mutex<Waiting>,
    job_came: Condvar,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Box<dyn FnOnce() + Send>>,
    closing: bool,
}

/// Work handed to [`Background`] threads. The results come out in the order the work was asked for, whatever order it was
/// finished in.
///
/// Dropping it skips the work that hasn't started.
#[derive(Debug)]
pub struct Requests<T> {
    /// Goes before the threads, so that they have nothing left to do when they end with it.
    asked: VecDeque<Arc<Slot<T>>>,
    threads: Background,
}

/// Where one piece of work leaves its result.
#[derive(Debug)]
struct Slot<T> {
    result: Mutex<Option<thread::Result<T>>>,
    done: Condvar,
}

impl Background {
    /// Starts `threads` threads, at least one.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses to start a thread.
    pub fn new(threads: usize) -> io::Result<Self> {
        let threads = threads.max(1);
        let mut this = Threads { queue: Arc::default(), handles: Vec::with_capacity(threads) };
        for index in 0..threads {
            let queue = this.queue.clone();
            let work = move || queue.work();
            this.handles.push(thread::Builder::new().name(format!("background {index}")).spawn(work)?);
        }
        let this = Self(Arc::new(this));
        this.step_back();
        Ok(this)
    }

    /// Starts one thread for every two the machine runs at once, which is one per core on most of them.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses to start a thread.
    pub fn for_this_machine() -> io::Result<Self> {
        Self::new(hardware_threads() / 2)
    }

    /// How many threads there are.
    pub fn threads(&self) -> usize {
        self.0.handles.len()
    }

    /// Lets the threads compete with all others from now on, because the player waits for what they do.
    pub fn hurry(&self) {
        self.set_priority(NORMAL);
    }

    /// Lets them step back again, as they did at the start.
    pub fn step_back(&self) {
        self.set_priority(BELOW_NORMAL);
    }

    fn set_priority(&self, priority: i32) {
        for handle in &self.0.handles {
            set_priority(handle.as_raw_handle(), priority);
        }
    }

    /// An empty list of requests for these threads.
    pub fn requests<T: Send + 'static>(&self) -> Requests<T> {
        Requests { threads: self.clone(), asked: VecDeque::new() }
    }
}

impl Queue {
    fn work(&self) {
        let mut state = self.lock();
        loop {
            if let Some(job) = state.jobs.pop_front() {
                drop(state);
                job();
                state = self.lock();
            } else if state.closing {
                return;
            } else {
                state = self.job_came.wait(state).expect(UNPOISONED);
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.state.lock().expect(UNPOISONED)
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        // Requests keep the threads alive, so all of them are gone, and what is left in the queue ends at once.
        self.queue.lock().closing = true;
        self.queue.job_came.notify_all();
        let current = thread::current().id();
        for handle in self.handles.drain(..) {
            // The last clone may go with the work that owned it, on one of the threads.
            if handle.thread().id() != current {
                // The panics of the work went to whoever collects the results.
                let _ = handle.join();
            }
        }
    }
}

impl<T: Send + 'static> Requests<T> {
    /// Asks for `work` to be done after everything asked before.
    pub fn ask(&mut self, work: impl FnOnce() -> T + Send + 'static) {
        let slot = Arc::new(Slot { result: Mutex::new(None), done: Condvar::new() });
        let wanted = Arc::downgrade(&slot);
        self.asked.push_back(slot);
        let job = move || {
            // Gone when the requests were dropped: nobody will ask for the result.
            let Some(slot) = wanted.upgrade() else { return };
            // The panic goes on where the result is collected, so nothing sees what it left half done.
            let result = catch_unwind(AssertUnwindSafe(work));
            *slot.result.lock().expect(UNPOISONED) = Some(result);
            slot.done.notify_all();
        };
        let queue = &self.threads.0.queue;
        queue.lock().jobs.push_back(Box::new(job));
        queue.job_came.notify_one();
    }

    /// The result of the oldest request, if it is finished. Never waits.
    ///
    /// # Panics
    ///
    /// Goes on with the panic of the work, if it had one.
    pub fn take_ready(&mut self) -> Option<T> {
        let result = self.asked.front()?.result.lock().expect(UNPOISONED).take()?;
        self.asked.pop_front();
        Some(result.unwrap_or_else(|panic| resume_unwind(panic)))
    }

    /// Waits for the result of the oldest request. `None` when there is no request left.
    ///
    /// # Panics
    ///
    /// Goes on with the panic of the work, if it had one.
    pub fn wait(&mut self) -> Option<T> {
        let slot = self.asked.pop_front()?;
        let unfinished = |result: &mut Option<_>| result.is_none();
        let mut result = slot.done.wait_while(slot.result.lock().expect(UNPOISONED), unfinished).expect(UNPOISONED);
        result.take().map(|result| result.unwrap_or_else(|panic| resume_unwind(panic)))
    }

    /// How many results are still to come.
    pub fn len(&self) -> usize {
        self.asked.len()
    }

    /// Whether every result was taken.
    pub fn is_empty(&self) -> bool {
        self.asked.is_empty()
    }
}

impl std::fmt::Debug for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Waiting").field("jobs", &self.jobs.len()).field("closing", &self.closing).finish()
    }
}

/// Does work that can wait with the lowest priority: only on processors that nobody else wants.
///
/// Don't take a lock in it that others need. Whoever waits for it would wait for all other programs, too.
pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
    with_priority(LOWEST, work)
}

/// Does a little work before all other programs: what happens under a lock that a thread of the frame may want at any time.
/// Otherwise a busy machine could stop this thread while it has the lock, and the frame would wait for both.
pub fn promptly<T>(work: impl FnOnce() -> T) -> T {
    with_priority(HIGHEST, work)
}

fn with_priority<T>(own: i32, work: impl FnOnce() -> T) -> T {
    struct Before {
        priority: i32,
        own: i32,
    }
    impl Drop for Before {
        fn drop(&mut self) {
            // Otherwise somebody has given the thread another priority meanwhile, which counts from now on.
            if priority() == self.own {
                set_priority(this_thread(), self.priority);
            }
        }
    }
    let _before = Before { priority: priority(), own };
    set_priority(this_thread(), own);
    work()
}

/// Priorities of threads as Windows counts them, from the highest of ordinary programs to the lowest.
const HIGHEST: i32 = 2;
const NORMAL: i32 = 0;
const BELOW_NORMAL: i32 = -1;
const LOWEST: i32 = -2;

/// What Windows takes for the thread that asks.
fn this_thread() -> RawHandle {
    const CURRENT: isize = -2;
    CURRENT as RawHandle
}

/// The priority of the thread that asks.
fn priority() -> i32 {
    // SAFETY: this is the signature in the Windows headers. The function touches no memory of the caller.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn GetThreadPriority(thread: *mut c_void) -> i32;
    }
    if cfg!(miri) { NORMAL } else { GetThreadPriority(this_thread()) }
}

fn set_priority(thread: RawHandle, priority: i32) {
    // SAFETY: this is the signature in the Windows headers. The function touches no memory of the caller, and a wrong handle
    // or priority only makes it fail.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    }
    if !cfg!(miri) {
        // If it fails, the thread still works, only with the priority it had.
        SetThreadPriority(thread, priority);
    }
}
