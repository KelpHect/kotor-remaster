use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification, FindFirstChangeNotificationW,
    FindNextChangeNotification,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::HSTRING;

use crate::Result;
use crate::error::Context;

/// How many things Windows lets a thread wait for, less the one that ends it.
const MOST_FOLDERS: usize = 63;

/// Calls a function when files in some folders came, went or changed, until it is dropped.
///
/// Windows only says that something happened, not what. Whoever is called looks again.
#[derive(Debug)]
pub struct FolderWatch {
    is_over: Arc<Event>,
    thread: Option<JoinHandle<()>>,
}

impl FolderWatch {
    /// Watches folders and everything below them. Those that don't exist are left out, and so are those after the 63rd.
    ///
    /// Saving a file makes several changes, and copying a mod makes thousands. `changed` is called when nothing more has
    /// happened for as long as `quiet`, on a thread of its own.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no event or thread left.
    pub fn new(folders: &[PathBuf], quiet: Duration, mut changed: impl FnMut() + Send + 'static) -> io::Result<Self> {
        let folders: Vec<Changes> =
            folders.iter().filter_map(|folder| Changes::watch(folder)).take(MOST_FOLDERS).collect();
        let is_over = Arc::new(Event::new().map_err(io::Error::other)?);
        let end = is_over.clone();
        let watch = move || {
            let handles: Vec<HANDLE> = [end.0].into_iter().chain(folders.iter().map(|folder| folder.0)).collect();
            let mut has_changed = false;
            loop {
                let time = if has_changed { quiet.as_millis() as u32 } else { INFINITE };
                // SAFETY: every handle is open as long as `folders` and `end` live.
                let result = unsafe { WaitForMultipleObjects(&handles, false, time) };
                if result == WAIT_TIMEOUT {
                    has_changed = false;
                    changed();
                    continue;
                }
                match (result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize).checked_sub(1) {
                    Some(folder) if folder < folders.len() => {
                        has_changed = true;
                        if !folders[folder].wait_for_more() {
                            return;
                        }
                    }
                    _ => return,
                }
            }
        };
        let thread = thread::Builder::new().name("folder watch".into()).spawn(watch)?;
        Ok(Self { is_over, thread: Some(thread) })
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        // SAFETY: the event is open.
        let _ = unsafe { SetEvent(self.is_over.0) };
        if let Some(thread) = self.thread.take().filter(|thread| thread.thread().id() != thread::current().id()) {
            // A panic of the function has been reported where it happened.
            let _ = thread.join();
        }
    }
}

/// An event that ends the thread.
#[derive(Debug)]
struct Event(HANDLE);

// SAFETY: any thread may use the handle of an event.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}

impl Event {
    fn new() -> Result<Self> {
        // SAFETY: an event without a name and with the usual rights needs no pointers.
        unsafe { CreateEventW(None, true, false, None) }.map(Self).during("CreateEventW")
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Signalled when something changes in a folder.
struct Changes(HANDLE);

// SAFETY: any thread may use the handle.
unsafe impl Send for Changes {}

impl Changes {
    fn watch(folder: &Path) -> Option<Self> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_CREATION;
        let path = HSTRING::from(&*folder.to_string_lossy());
        // SAFETY: the path lives for the call.
        unsafe { FindFirstChangeNotificationW(&path, true, what) }.map(Self).ok()
    }

    /// Whether the handle works on.
    fn wait_for_more(&self) -> bool {
        // SAFETY: the handle is open.
        unsafe { FindNextChangeNotification(self.0) }.is_ok()
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        let _ = unsafe { FindCloseChangeNotification(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;
    use std::time::Instant;

    use super::*;

    const QUIET: Duration = Duration::from_millis(200);
    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn many_changes_at_once_are_few_calls() {
        let folder = std::env::temp_dir().join(format!("ke-platform-watch-{}", std::process::id()));
        fs::create_dir_all(folder.join("inner")).expect("the temporary folder can be written");
        let write =
            |i: u32| fs::write(folder.join(format!("inner/{i}.txt")), "new").expect("the folder can be written");
        let (called, calls) = mpsc::channel();
        let watch = FolderWatch::new(&[folder.join("missing"), folder.clone()], QUIET, move || {
            called.send(()).expect("the test listens");
        });
        let watch = watch.expect("a folder can be watched");
        // The first call, and all that follow it closely.
        let count_calls = || {
            calls.recv_timeout(LONG).expect("the change was noticed");
            1 + std::iter::from_fn(|| calls.recv_timeout(QUIET * 4).ok()).count()
        };
        let start = Instant::now();
        (0..100).for_each(write);
        // A slow machine leaves time for more calls, and Windows can report the time of a file later than its content.
        let most = 5 + start.elapsed().div_duration_f32(QUIET) as usize;
        let count = count_calls();
        assert!(count <= most, "{count} calls instead of {most}");
        write(7);
        count_calls();
        fs::remove_file(folder.join("inner/7.txt")).expect("it was just written");
        count_calls();
        drop(watch);
        write(8);
        assert_eq!(calls.recv(), Err(mpsc::RecvError), "nobody watches any more");
        fs::remove_dir_all(&folder).expect("nobody uses it");
    }
}
