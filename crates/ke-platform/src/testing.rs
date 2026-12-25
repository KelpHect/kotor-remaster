//! Ways to prove that a piece of code runs without allocating and without waiting for another thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::marker::PhantomData;
use std::os::windows::io::AsRawHandle;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{ResumeThread, SuspendThread};
use windows::core;

use crate::Result;
use crate::error::Context;

/// The allocator of the system, which counts what [`count_allocations`] asks for.
///
/// A test program uses it with `#[global_allocator]`.
#[derive(Debug)]
pub struct WatchedAllocator;

thread_local! {
    /// How often this thread allocated or freed memory.
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

/// How often this thread allocates or frees memory while `work` runs.
pub fn count_allocations(work: impl FnOnce()) -> usize {
    let before = COUNT.get();
    work();
    COUNT.get() - before
}

// SAFETY: every call goes on to the allocator of the system unchanged. The counter is a plain number of the thread, which
// allocates nothing itself.
unsafe impl GlobalAlloc for WatchedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller promises the same to us.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        count();
        // SAFETY: the caller promises the same to us.
        unsafe { System.dealloc(memory, layout) }
    }
}

fn count() {
    // A thread that ends frees memory after its counter is gone.
    let _ = COUNT.try_with(|count| count.set(count.get() + 1));
}

/// Another thread that stands still, wherever it was, until this is dropped.
///
/// It may hold any lock, also that of the memory. So until then, nothing here may allocate or print.
#[derive(Debug)]
pub struct Frozen<'thread> {
    handle: HANDLE,
    thread: PhantomData<&'thread ()>,
}

impl<'thread> Frozen<'thread> {
    /// Stops a thread.
    ///
    /// # Errors
    ///
    /// Fails when Windows refuses.
    pub fn new<T>(thread: &'thread JoinHandle<T>) -> Result<Self> {
        let handle = HANDLE(thread.as_raw_handle());
        // SAFETY: the handle is open as long as the `JoinHandle` is borrowed, and the thread is only stopped, not changed.
        if unsafe { SuspendThread(handle) } == u32::MAX {
            return Err(core::Error::from_thread()).during("SuspendThread");
        }
        // Windows returns a little before the thread has really stopped.
        let start = Instant::now();
        while start.elapsed() < Duration::from_micros(30) {
            std::hint::spin_loop();
        }
        Ok(Self { handle, thread: PhantomData })
    }
}

impl Drop for Frozen<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle is still borrowed, and the thread was stopped by this value.
        unsafe { ResumeThread(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use super::*;

    #[global_allocator]
    static ALLOCATOR: WatchedAllocator = WatchedAllocator;

    #[test]
    fn counts_what_this_thread_allocates_and_frees() {
        assert_eq!(count_allocations(|| {}), 0);
        assert_eq!(count_allocations(|| drop(black_box(Box::new(1)))), 2);
        let other = count_allocations(|| {
            let numbers = [1, 2, 3];
            assert_eq!(numbers.iter().sum::<i32>(), 6);
        });
        assert_eq!(other, 0);
    }

    #[test]
    fn a_frozen_thread_stands_still_and_goes_on() {
        let count = Arc::new(AtomicU64::new(0));
        let thread = {
            let count = count.clone();
            thread::spawn(move || while count.fetch_add(1, Ordering::Relaxed) < u64::MAX / 2 {})
        };
        while count.load(Ordering::Relaxed) == 0 {
            thread::yield_now();
        }
        let frozen = Frozen::new(&thread).expect("a thread can be stopped");
        let before = count.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(5));
        assert_eq!(count.load(Ordering::Relaxed), before);
        drop(frozen);
        while count.load(Ordering::Relaxed) == before {
            thread::yield_now();
        }
        count.store(u64::MAX / 2, Ordering::Relaxed);
        thread.join().expect("the thread ends");
    }
}
