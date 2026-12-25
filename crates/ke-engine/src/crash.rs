//! Crash records: what is known about a failure, in a folder of its own.

use std::backtrace::Backtrace;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use std::{env, fs, io, panic, process, thread};

use ke_gpu::Device;
use ke_platform::Fault;

use crate::TITLE;
use crate::folders::Folders;

/// Records that are kept, the new one included. A dump file of the graphics driver can have hundreds of megabytes.
const KEPT: usize = 5;

/// The open device, which knows most about its own failure and which any thread's panic may be about.
static DEVICE: Mutex<Option<Device>> = Mutex::new(None);

/// Where records go, and the dump files that Direct3D makes before there is a record.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Folder of the record that this run has written.
static RECORD: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Has a record written when a thread panics and when native code fails. Tells the player about the latter, because the program
/// can't go on after it.
pub fn watch(folders: &Folders, attended: bool) -> io::Result<()> {
    // Only the first call of a run counts.
    let _ = FOLDER.set(folders.crashes());
    watch_panics();
    ke_platform::watch_faults(move |fault| {
        let failure = fault.to_string();
        ke_log::error!("{failure}");
        let record = write(&failure, None);
        if let Some(folder) = &record {
            write_dump(fault, folder);
        }
        if attended {
            let message = "The game had to close because the graphics driver or another part of Windows failed.\n\n\
                           If this happens again, install the newest driver for your graphics card.";
            tell(message, record.as_deref());
        }
        // The other threads don't know that one of them stands still, and would wait for it.
        process::exit(NATIVE_FAILURE);
    })
}

/// What the program returns after a failure of native code.
const NATIVE_FAILURE: i32 = 71;

/// Shows a message to the player, and where the record is.
pub fn tell(message: &str, record: Option<&Path>) {
    let place = record.map(|folder| format!("\n\nA report is in this folder:\n{}", folder.display()));
    ke_platform::show_error(TITLE, &format!("{message}{}", place.unwrap_or_default()));
}

fn write_dump(fault: &Fault, folder: &Path) {
    if let Err(error) = fault.write_dump(&folder.join("program.dmp")) {
        ke_log::error!("no dump of the program: {error}");
    }
}

fn watch_panics() {
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        print(panic);
        let message = panic.payload_as_str().unwrap_or("no message");
        let place = panic.location().map(ToString::to_string).unwrap_or_default();
        let thread = thread::current().name().unwrap_or("unnamed").to_owned();
        let failure = format!("the thread \"{thread}\" panicked at {place}: {message}");
        ke_log::error!("{failure}");
        write(&failure, Some(&Backtrace::force_capture()));
    }));
}

/// Lets records tell about this device until the result is dropped.
#[must_use]
pub fn watch_device(device: &Device) -> WatchedDevice {
    *DEVICE.lock().expect("nothing panics while it holds the lock") = Some(device.clone());
    WatchedDevice
}

/// See [`watch_device`].
pub struct WatchedDevice;

impl Drop for WatchedDevice {
    fn drop(&mut self) {
        if let Ok(mut device) = DEVICE.lock() {
            *device = None;
        }
    }
}

/// Writes the record of a failure, at the place where most is known about it. Returns its folder.
///
/// A run has one record. Whatever fails after the first failure is most likely its consequence, and only goes to the log.
pub fn write(failure: &str, stack: Option<&Backtrace>) -> Option<PathBuf> {
    // Taken when another thread is writing, or this one has failed at it.
    let mut record = RECORD.try_lock().ok()?;
    if record.is_none() {
        match create(failure, stack) {
            Ok(folder) => {
                ke_log::info!("crash record: {}", folder.display());
                *record = Some(folder);
            }
            Err(error) => ke_log::error!("no crash record: {error}"),
        }
    }
    record.clone()
}

fn create(failure: &str, stack: Option<&Backtrace>) -> io::Result<PathBuf> {
    let time = ke_log::Utc(SystemTime::now()).to_string();
    let all = FOLDER.get().ok_or_else(|| io::Error::other("nobody has said where it goes"))?;
    let folder = all.join(time.replace(':', "-"));
    fs::create_dir_all(&folder)?;
    let mut text = String::new();
    // Writing to a string can't fail.
    let _ = writeln!(text, "{} {}, {time}\n", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let _ = writeln!(text, "FAILURE\n{failure}\n");
    let _ = writeln!(text, "GRAPHICS\n{}", graphics(&folder));
    if let Some(stack) = stack {
        let _ = writeln!(text, "STACK\n{stack}");
    }
    let _ = writeln!(text, "LOG\n{}", ke_log::recent().join("\n"));
    fs::write(folder.join("report.txt"), text)?;
    remove_old(all)?;
    Ok(folder)
}

/// Tells about the open device. Its dump file moves into the record.
fn graphics(record: &Path) -> String {
    // A thread that panics may hold the lock itself.
    let Some(device) = DEVICE.try_lock().ok().and_then(|device| device.clone()) else {
        return "no device is open\n".into();
    };
    let caps = device.caps();
    let mut text = format!("{}, driver {}\n{}\n", caps.adapter, caps.driver, device.memory());
    match device.removal() {
        None => text.push_str("the device works\n"),
        Some(mut removal) => {
            if let Some(dump) = &mut removal.dump {
                let moved = record.join("graphics.dxdmp");
                if fs::rename(&*dump, &moved).is_ok() {
                    *dump = moved;
                }
            }
            let _ = write!(text, "{removal}");
        }
    }
    text
}

/// Deletes all but the newest records. Their names are dates, so the order of names is that of time.
fn remove_old(all: &Path) -> io::Result<()> {
    let mut records: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(all)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            records.push(entry.path());
        }
    }
    records.sort();
    for old in records.iter().rev().skip(KEPT) {
        fs::remove_dir_all(old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_records_stay() {
        let all = env::temp_dir().join(format!("ke-engine-records-{}", process::id()));
        for day in 1..=8 {
            let record = all.join(format!("2026-12-{day:02} 06-14-09 UTC"));
            fs::create_dir_all(&record).expect("the folder for temporary files is writable");
            fs::write(record.join("report.txt"), "text").expect("a new file");
        }
        fs::write(all.join("game.dxdmp"), "a dump without a record").expect("a new file");
        remove_old(&all).expect("the old ones can go");
        let mut left: Vec<String> = fs::read_dir(&all)
            .expect("the folder is still there")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy()[..10].to_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["2026-12-04", "2026-12-05", "2026-12-06", "2026-12-07", "2026-12-08", "game.dxdmp"]);
        fs::remove_dir_all(all).expect("the folder made above");
    }
}
