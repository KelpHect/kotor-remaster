//! Messages of the running program: to a file, to the console, and the last ones for a crash report.
//!
//! ```
//! ke_log::info!("opened {}", "end_m01aa");
//! assert!(ke_log::recent().last().is_some_and(|line| line.ends_with("opened end_m01aa")));
//! ```
//!
//! Any thread may write, except the one that mixes sound: a message takes a lock and allocates.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// How much a message matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Level {
    /// Something failed that the player or developer has to know about.
    Error,
    /// Something is wrong, and the program goes on without it.
    Warn,
    /// What the program did, in a few lines per minute.
    Info,
    /// Details for finding a fault.
    Debug,
}

/// Where messages go besides the memory of the last ones.
#[derive(Clone, Copy, Debug)]
pub struct Settings<'a> {
    /// The least important messages that are kept.
    pub level: Level,
    /// The log file. The one of the run before is kept beside it as `<name>.previous.<extension>`.
    pub file: Option<&'a Path>,
    /// Also write to standard error.
    pub console: bool,
}

/// How many lines a crash report gets.
const REMEMBERED: usize = 200;

static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
static LOG: Mutex<Log> = Mutex::new(Log { start: None, file: None, console: false, recent: VecDeque::new() });

struct Log {
    /// The first message starts the clock.
    start: Option<Instant>,
    file: Option<File>,
    console: bool,
    recent: VecDeque<String>,
}

fn log() -> MutexGuard<'static, Log> {
    LOG.lock().expect("no message panics while it is written")
}

/// Sends messages to the places in `settings` from now on.
///
/// # Errors
///
/// Fails when the file can't be made. Messages then go to the other places.
pub fn start(settings: &Settings<'_>) -> io::Result<()> {
    LEVEL.store(settings.level as u8, Ordering::Relaxed);
    let file = settings.file.map(open).transpose();
    let mut log = log();
    log.console = settings.console;
    log.file = None;
    log.file = file?;
    drop(log);
    write(Level::Info, module_path!(), format_args!("log of {}", Utc(SystemTime::now())));
    Ok(())
}

fn open(path: &Path) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if path.exists() {
        let extension = path.extension().map_or_else(|| "log".into(), |e| e.to_string_lossy().into_owned());
        fs::rename(path, path.with_extension(format!("previous.{extension}")))?;
    }
    File::create(path)
}

/// The last messages, oldest first, one line each.
pub fn recent() -> Vec<String> {
    log().recent.iter().cloned().collect()
}

/// Whether messages of this level are kept, for a message that is costly to put together.
pub fn enabled(level: Level) -> bool {
    level as u8 <= LEVEL.load(Ordering::Relaxed)
}

/// Writes a message. Use the macros, which fill in the module.
pub fn write(level: Level, module: &str, text: fmt::Arguments<'_>) {
    if !enabled(level) {
        return;
    }
    let name = match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN ",
        Level::Info => "info ",
        Level::Debug => "debug",
    };
    // Put together before the lock is taken, because the values may write messages of their own.
    let text = text.to_string();
    let mut log = log();
    let seconds = log.start.get_or_insert_with(Instant::now).elapsed().as_secs_f64();
    let line = format!("{seconds:9.3} {name} {module}: {text}");
    if let Some(file) = &mut log.file {
        // Each line goes to the system at once, so a crash of the program loses none. A full disk must not stop it.
        let _ = writeln!(file, "{line}");
    }
    if log.console {
        let _ = writeln!(io::stderr(), "{line}");
    }
    if log.recent.len() == REMEMBERED {
        log.recent.pop_front();
    }
    log.recent.push_back(line);
}

/// Reports a failure. Takes the same arguments as `format!`.
#[macro_export]
macro_rules! error {
    ($($message:tt)+) => { $crate::write($crate::Level::Error, ::core::module_path!(), ::core::format_args!($($message)+)) };
}

/// Reports something wrong that the program goes on without. Takes the same arguments as `format!`.
#[macro_export]
macro_rules! warn {
    ($($message:tt)+) => { $crate::write($crate::Level::Warn, ::core::module_path!(), ::core::format_args!($($message)+)) };
}

/// Reports what the program did. Takes the same arguments as `format!`.
#[macro_export]
macro_rules! info {
    ($($message:tt)+) => { $crate::write($crate::Level::Info, ::core::module_path!(), ::core::format_args!($($message)+)) };
}

/// Reports a detail for finding a fault. Takes the same arguments as `format!`.
#[macro_export]
macro_rules! debug {
    ($($message:tt)+) => { $crate::write($crate::Level::Debug, ::core::module_path!(), ::core::format_args!($($message)+)) };
}

/// Shows a time as `2026-12-25 06:14:09 UTC`.
#[derive(Clone, Copy, Debug)]
pub struct Utc(pub SystemTime);

impl fmt::Display for Utc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        let (days, time) = (seconds / 86_400, seconds % 86_400);
        // Counts years from March, so that the leap day comes last, in cycles of 400 years.
        let day = days + 719_468;
        let of_era = day % 146_097;
        let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_from_march = (5 * of_year + 2) / 153;
        let day_of_month = of_year - (153 * month_from_march + 2) / 5 + 1;
        let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
        let year = day / 146_097 * 400 + year_of_era + u64::from(month <= 2);
        let (hour, minute, second) = (time / 3600, time / 60 % 60, time % 60);
        write!(f, "{year}-{month:02}-{day_of_month:02} {hour:02}:{minute:02}:{second:02} UTC")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// One test, because the log is one for the whole program.
    #[test]
    fn messages_reach_the_file_and_the_memory() {
        let folder = std::env::temp_dir().join(format!("ke-log-{}", std::process::id()));
        let path = folder.join("engine.log");
        for run in ["first", "second"] {
            start(&Settings { level: Level::Info, file: Some(&path), console: false }).expect("a writable folder");
            warn!("{run} run, {}", 7);
            debug!("nobody asked for this");
        }
        let (now, before) = (fs::read_to_string(&path), fs::read_to_string(folder.join("engine.previous.log")));
        let now = now.expect("the log of this run");
        assert!(
            now.contains("WARN  ke_log::tests: second run, 7\n") && !now.contains("first") && !now.contains("nobody")
        );
        assert!(before.expect("the log of the run before").contains("first run, 7"));

        for i in 0..REMEMBERED + 5 {
            info!("line {i}");
        }
        let lines = recent();
        assert_eq!(lines.len(), REMEMBERED);
        assert!(lines[0].ends_with("line 5") && lines[REMEMBERED - 1].ends_with("line 204"), "{}", lines[0]);

        start(&Settings { level: Level::Error, file: None, console: false }).expect("nothing to open");
        warn!("too unimportant");
        assert!(!recent().iter().any(|line| line.contains("too unimportant")));
        fs::remove_dir_all(folder).expect("the folder made above");
    }

    #[test]
    fn dates_are_those_of_the_calendar() {
        for (seconds, date) in [
            (0, "1970-01-01 00:00:00 UTC"),
            (951_782_399, "2000-02-28 23:59:59 UTC"),
            (951_782_400, "2000-02-29 00:00:00 UTC"),
            (1_798_178_049, "2026-12-25 05:54:09 UTC"),
            (4_107_542_400, "2100-03-01 00:00:00 UTC"),
        ] {
            assert_eq!(Utc(UNIX_EPOCH + Duration::from_secs(seconds)).to_string(), date);
        }
    }
}
