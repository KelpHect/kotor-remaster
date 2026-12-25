//! DirectX dump files.
//!
//! When a GPU hangs, Windows stops it and tells Direct3D. Direct3D then writes what it, the driver and the card know into a
//! file for PIX.

use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_DEVICE_ERROR_NONE, D3D12_DUMP_FILE_DRIVER_TIER_NOT_SUPPORTED, D3D12_FEATURE_DATA_DUMP_FILE,
    D3D12_FEATURE_DUMP_FILE, ID3D12Device10, ID3D12DeviceDumpFile,
};
use windows::core::{Interface, PCWSTR};

/// What a DirectX dump file holds after a hang.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DumpFiles {
    /// Windows doesn't make any.
    Unsupported,
    /// What Direct3D knows. The driver adds nothing.
    Direct3D,
    /// What Direct3D, the driver and the card know.
    Driver,
}

/// Direct3D calls back without saying for which device and without a pointer of ours.
static STATE: Mutex<State> = Mutex::new(State { folder: None, progress: Progress::None });
static PROGRESSED: Condvar = Condvar::new();

struct State {
    /// Where the files go. Direct3D deletes its own when the call returns.
    folder: Option<PathBuf>,
    progress: Progress,
}

#[derive(Clone, Debug, PartialEq)]
enum Progress {
    None,
    Writing,
    Written(Option<PathBuf>),
}

/// What dump files of this device hold.
pub(crate) fn support(device: &ID3D12Device10) -> DumpFiles {
    let mut feature = D3D12_FEATURE_DATA_DUMP_FILE::default();
    let size = size_of_val(&feature) as u32;
    // SAFETY: the struct is the one the feature is documented with.
    let asked = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_DUMP_FILE, (&raw mut feature).cast(), size) };
    if asked.is_err() || !feature.SupportedByOS.as_bool() {
        DumpFiles::Unsupported
    } else if feature.DumpFileDriverTier == D3D12_DUMP_FILE_DRIVER_TIER_NOT_SUPPORTED {
        DumpFiles::Direct3D
    } else {
        DumpFiles::Driver
    }
}

/// Has a copy of every dump file put into `folder`.
pub(crate) fn keep(device: &ID3D12Device10, folder: &Path) {
    STATE.lock().expect("dump lock is never poisoned").folder = Some(folder.to_owned());
    if let Ok(files) = device.cast::<ID3D12DeviceDumpFile>() {
        // SAFETY: the callbacks live as long as the program.
        unsafe { files.SetDumpFileCallbacks(Some(begin), Some(end)) };
    }
}

/// The dump file of a failure that was just noticed. Waits until Direct3D has written it.
pub(crate) fn collect(device: &ID3D12Device10) -> Option<PathBuf> {
    let files = device.cast::<ID3D12DeviceDumpFile>().ok()?;
    // SAFETY: a query without arguments.
    let error = unsafe { files.GetDeviceErrorCode() };
    // Without an error of the GPU the device was removed for another reason, and there will be no file.
    if error == D3D12_DEVICE_ERROR_NONE { None } else { wait_for_file(Duration::from_secs(5)) }
}

/// Gives Direct3D some time to begin a file and then as much as it needs to finish it, within reason.
fn wait_for_file(begin_within: Duration) -> Option<PathBuf> {
    let state = STATE.lock().expect("dump lock is never poisoned");
    let nothing = |state: &mut State| state.progress == Progress::None;
    let (state, _) = PROGRESSED.wait_timeout_while(state, begin_within, nothing).expect("dump lock is never poisoned");
    let writing = |state: &mut State| state.progress == Progress::Writing;
    let (mut state, _) =
        PROGRESSED.wait_timeout_while(state, Duration::from_secs(60), writing).expect("dump lock is never poisoned");
    match std::mem::replace(&mut state.progress, Progress::None) {
        Progress::Written(file) => file,
        Progress::None | Progress::Writing => None,
    }
}

/// Direct3D is about to write a file. Returning 1 lets it.
unsafe extern "system" fn begin(_flags: u64) -> u32 {
    advance(Progress::Writing);
    1
}

/// Direct3D has written a file, which exists until this returns.
unsafe extern "system" fn end(path: PCWSTR) {
    // SAFETY: Direct3D passes a terminated string that lives for this call.
    let file = PathBuf::from(OsString::from_wide(unsafe { path.as_wide() }));
    let folder = STATE.lock().ok().and_then(|state| state.folder.clone());
    advance(Progress::Written(folder.and_then(|folder| copy_into(&folder, &file))));
}

fn copy_into(folder: &Path, file: &Path) -> Option<PathBuf> {
    let copy = folder.join(file.file_name()?);
    fs::create_dir_all(folder).and_then(|()| fs::copy(file, &copy)).ok().map(|_| copy)
}

/// Called from Direct3D, which a panic must not reach.
fn advance(to: Progress) {
    if let Ok(mut state) = STATE.lock() {
        state.progress = to;
        PROGRESSED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt as _;

    use super::*;

    /// No GPU can be made to hang in a test, so the test calls what Direct3D would call. One test, because there is one
    /// state for the whole program.
    #[test]
    fn a_dump_file_is_waited_for_and_copied() {
        let folder = std::env::temp_dir().join(format!("ke-gpu-dump-{}", std::process::id()));
        let (theirs, ours) = (folder.join("theirs"), folder.join("ours"));
        fs::create_dir_all(&theirs).expect("the folder for temporary files is writable");
        let file = theirs.join("game.dxdmp");
        assert_eq!(wait_for_file(Duration::from_millis(10)), None, "nothing happened");

        STATE.lock().expect("no other test uses it").folder = Some(ours.clone());
        // SAFETY: the callback takes any value.
        assert_eq!(unsafe { begin(0) }, 1, "the file is wanted");
        let direct3d = {
            let file = file.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                fs::write(&file, b"state of the GPU").expect("a writable folder");
                let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: `path` is terminated and lives for the call.
                unsafe { end(PCWSTR(path.as_ptr())) };
                fs::remove_file(&file).expect("the file is still there");
            })
        };
        let copy = wait_for_file(Duration::ZERO).expect("the file that is being written");
        direct3d.join().expect("the callback returns");
        assert_eq!(copy, ours.join("game.dxdmp"));
        assert_eq!(fs::read(&copy).expect("a copy"), b"state of the GPU");
        assert_eq!(wait_for_file(Duration::ZERO), None, "each file is handed out once");
        fs::remove_dir_all(folder).expect("the folder made above");
    }
}
