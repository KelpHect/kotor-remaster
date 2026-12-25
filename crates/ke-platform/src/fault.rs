//! Failures of native code, which Rust knows nothing about: those in a graphics driver, for example.

use std::fs::File;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use std::{fmt, io, thread};

use windows::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HANDLE};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_EXECUTE_HANDLER, EXCEPTION_POINTERS, MINIDUMP_EXCEPTION_INFORMATION,
    MiniDumpWithIndirectlyReferencedMemory, MiniDumpWithThreadInfo, MiniDumpWithUnloadedModules, MiniDumpWriteDump,
    RaiseException, SetUnhandledExceptionFilter,
};
use windows::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId};

/// A failure of native code. The thread that failed stands still as long as this exists.
#[derive(Debug)]
pub struct Fault {
    /// What Windows calls the failure, such as 0xC0000005 for an access to memory that isn't there.
    code: u32,
    /// The file name of the library where it happened, and how far from its start.
    library: String,
    offset: usize,
    thread: u32,
    details: *const EXCEPTION_POINTERS,
}

// SAFETY: the pointer belongs to the thread that failed. It waits until whoever has the fault is done with it.
unsafe impl Send for Fault {}

/// The way to the thread that writes about the failure.
struct Watch {
    faults: SyncSender<Fault>,
    is_done: Mutex<Receiver<()>>,
}

static WATCH: OnceLock<Watch> = OnceLock::new();
/// A second failure, such as one while writing about the first, goes to Windows.
static FAILED: AtomicBool = AtomicBool::new(false);

/// How long writing about a failure may take. The memory may be in such disorder that it never ends.
const LONGEST: Duration = Duration::from_secs(30);

/// Has `tell` called when native code fails. It runs on a thread of its own, and the program ends after it. Only the first call
/// counts.
///
/// # Errors
///
/// Fails when Windows has no thread left.
pub fn watch_faults(tell: impl FnOnce(&Fault) + Send + 'static) -> io::Result<()> {
    let ((faults, failed), (done, is_done)) = (mpsc::sync_channel(1), mpsc::sync_channel(1));
    // The thread is there before it is needed, because afterwards nobody can be sure to get one.
    thread::Builder::new().name("faults".into()).spawn(move || {
        if let Ok(fault) = failed.recv() {
            tell(&fault);
            let _ = done.send(());
        }
    })?;
    if WATCH.set(Watch { faults, is_done: Mutex::new(is_done) }).is_ok() {
        // SAFETY: the function has the signature that Windows asks for and lives as long as the program.
        unsafe { SetUnhandledExceptionFilter(Some(on_failure)) };
    }
    Ok(())
}

/// Fails the way that a driver does, for those who want to see what happens then.
pub fn provoke_fault() {
    // SAFETY: it does nothing but call the handlers for failures.
    unsafe { RaiseException(EXCEPTION_ACCESS_VIOLATION.0 as u32, 0, None) };
}

unsafe extern "system" fn on_failure(details: *const EXCEPTION_POINTERS) -> i32 {
    let Some(watch) = WATCH.get() else { return EXCEPTION_CONTINUE_SEARCH };
    if FAILED.swap(true, Ordering::Relaxed) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // SAFETY: Windows passes a record that stays valid until this function returns.
    let (code, address) = unsafe {
        let record = &*(*details).ExceptionRecord;
        (record.ExceptionCode.0 as u32, record.ExceptionAddress as usize)
    };
    let (library, offset) = library_at(address);
    // SAFETY: a call without arguments.
    let thread = unsafe { GetCurrentThreadId() };
    // Nobody else ever takes the lock.
    if watch.faults.send(Fault { code, library, offset, thread, details }).is_ok()
        && let Ok(is_done) = watch.is_done.try_lock()
    {
        let _ = is_done.recv_timeout(LONGEST);
    }
    EXCEPTION_EXECUTE_HANDLER
}

/// The file name of the library that an address belongs to, and how far from its start it is. Without a library the name is
/// empty.
fn library_at(address: usize) -> (String, usize) {
    let mut memory = MEMORY_BASIC_INFORMATION::default();
    let mut path = [0; 512];
    // SAFETY: Windows only looks up what lies at the address. The record and the slice are valid for the calls.
    let length = unsafe {
        VirtualQuery(Some(address as *const _), &mut memory, size_of::<MEMORY_BASIC_INFORMATION>());
        K32GetMappedFileNameW(GetCurrentProcess(), address as *const _, &mut path)
    };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    let name = path.rsplit('\\').next().unwrap_or_default().to_owned();
    let start = if name.is_empty() { 0 } else { memory.AllocationBase as usize };
    (name, address - start)
}

impl Fault {
    /// Writes what the threads of the program were doing, for a debugger: their stacks, and the memory that these point to. It
    /// has a few megabytes.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn write_dump(&self, path: &Path) -> io::Result<()> {
        let file = File::create(path)?;
        let failure = MINIDUMP_EXCEPTION_INFORMATION {
            ThreadId: self.thread,
            ExceptionPointers: self.details.cast_mut(),
            ClientPointers: false.into(),
        };
        let what = MiniDumpWithIndirectlyReferencedMemory | MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules;
        // SAFETY: the file is open for writing, and the record lives as long as the thread that failed waits.
        unsafe {
            let file = HANDLE(file.as_raw_handle());
            MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), file, what, Some(&failure), None, None)
        }
        .map_err(io::Error::other)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { code, library, offset, thread, .. } = self;
        write!(f, "native code failed with {code:#010x} at {library}+{offset:#x} in thread {thread}")
    }
}
