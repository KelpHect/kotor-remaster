use std::fs::File;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_READ_ATTRIBUTES, FileBasicInfo, FileIdInfo,
    GetDiskFreeSpaceExW, GetFileInformationByHandleEx,
};
use windows::core::PCWSTR;

/// Proves that a file is still the same without reading it: as long as it is, it has the same stamp.
///
/// The usual comparison of size and time of writing proves nothing. Whoever copies or unpacks a file sets that time, so
/// two pictures of one mod can have the same, and a file that is written twice within a few milliseconds keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    /// The number of its drive.
    pub drive: u64,
    /// Its number on the drive.
    pub file: [u8; 16],
    /// How many bytes it has.
    pub size: u64,
    /// When anything about it changed last, in steps of 100 ns since 1601. Programs don't set this time, Windows does.
    pub changed: u64,
}

impl FileStamp {
    /// The stamp of the file at this place.
    ///
    /// `None` when it can't prove anything: there is no such file, its file system doesn't say when it changed (FAT), or
    /// that was less than two seconds ago, so that the next change could get the same time.
    pub fn of(path: &Path) -> Option<Self> {
        // The clock is read before the file, so whatever happens to the file from now on happens at a later time.
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?;
        let file = File::options().access_mode(FILE_READ_ATTRIBUTES.0).open(path).ok()?;
        // SAFETY: these are the structures that belong to the classes.
        let (times, id): (FILE_BASIC_INFO, FILE_ID_INFO) =
            unsafe { (details(&file, FileBasicInfo)?, details(&file, FileIdInfo)?) };
        let changed = times.ChangeTime as u64;
        // A file system that doesn't know says 0, which is before 1970.
        if now.abs_diff(since_1970(changed)?) < SETTLED {
            return None;
        }
        let size = file.metadata().ok()?.len();
        Some(Self { drive: id.VolumeSerialNumber, file: id.FileId.Identifier, size, changed })
    }
}

/// Clocks of file systems go in steps: 16 ms on this computer, up to a second on others in the network.
const SETTLED: Duration = Duration::from_secs(2);

/// Converts from the time that Windows gives files.
fn since_1970(time: u64) -> Option<Duration> {
    const STEPS: u64 = 10_000_000;
    const FROM_1601_TO_1970: Duration = Duration::from_secs(11_644_473_600);
    Duration::new(time / STEPS, (time % STEPS) as u32 * 100).checked_sub(FROM_1601_TO_1970)
}

/// What Windows knows about an open file.
///
/// # Safety
///
/// `T` is the structure that belongs to the class.
unsafe fn details<T: Default>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> Option<T> {
    let mut details = T::default();
    let size = size_of::<T>() as u32;
    // SAFETY: the file is open, and Windows writes at most `size` bytes, a `T` according to the caller.
    unsafe { GetFileInformationByHandleEx(HANDLE(file.as_raw_handle()), class, (&raw mut details).cast(), size) }
        .ok()?;
    Some(details)
}

/// How many bytes the user can still write on the disk with this folder. `None` when Windows doesn't say.
pub fn free_space(folder: &Path) -> Option<u64> {
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: the name ends with a zero, and `free` is valid for the call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, FileTimes};
    use std::os::windows::fs::FileTimesExt as _;
    use std::path::PathBuf;
    use std::thread;
    use std::time::Instant;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("ke-platform-{test}-{}", std::process::id()));
            fs::create_dir_all(&folder).expect("the temporary folder can be written");
            Self(folder)
        }

        fn write(&self, name: &str, content: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, content).expect("the temporary folder can be written");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Waits until the last change is long enough ago.
    fn stamp(path: &Path) -> FileStamp {
        let start = Instant::now();
        loop {
            if let Some(stamp) = FileStamp::of(path) {
                return stamp;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "the file never gets a stamp");
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn no_change_can_hide() {
        let folder = Folder::new("stamps");
        let [file, other] = ["one", "other"].map(|name| folder.write(name, "red"));
        let before = stamp(&file);
        assert_eq!(fs::read(&file).expect("it was just written"), b"red");
        assert_eq!(FileStamp::of(&file), Some(before), "reading is no change");
        let stamp_of_other = stamp(&other);
        assert_ne!((before.drive, before.file), (stamp_of_other.drive, stamp_of_other.file), "each has its number");

        // As a program does that unpacks another version of the file.
        let details = fs::metadata(&file).expect("the file is there");
        let [modified, created] = [details.modified(), details.created()].map(|time| time.expect("Windows has it"));
        folder.write("one", "new");
        let times = FileTimes::new().set_modified(modified).set_created(created);
        let changed = File::options().write(true).open(&file).and_then(|file| file.set_times(times));
        changed.expect("the file can be written");
        let now = fs::metadata(&file).expect("the file is there");
        assert_eq!((now.len(), now.modified().ok(), now.created().ok()), (3, Some(modified), Some(created)));
        assert_ne!(stamp(&file), before);
    }

    #[test]
    fn a_disk_says_how_much_is_free() {
        let folder = Folder::new("free");
        assert!(free_space(&folder.0).is_some_and(|free| free > 0));
        assert_eq!(free_space(&folder.0.join("missing")), None);
    }

    #[test]
    fn a_file_that_has_just_changed_has_no_stamp() {
        let folder = Folder::new("fresh");
        loop {
            let start = Instant::now();
            let file = folder.write("one", "red");
            let stamp = FileStamp::of(&file);
            // When the machine stands still for a second, this round proves nothing.
            if start.elapsed() < Duration::from_secs(1) {
                assert_eq!(stamp, None);
                break;
            }
        }
        assert_eq!(FileStamp::of(&folder.0.join("missing")), None);
    }
}
