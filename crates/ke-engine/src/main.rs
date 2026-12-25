//! The program: window, input, frame loop, command line and settings.

mod crash;
mod failure;
mod options;
mod pacing;
mod render;
mod tools;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::{env, io, panic};

use ke_platform::{OnTime, Window, WindowDesc, WindowHandle};

use failure::Failure;
use options::{Options, USAGE};

/// What the program calls itself to the player.
const TITLE: &str = "KOTOR Remaster";

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned());
    let options = match Options::parse(arguments) {
        Ok(options) => options,
        Err(mistake) => {
            eprintln!("{mistake}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if let Err(error) = start_log(&options) {
        ke_log::warn!("no log file: {error}");
    }
    crash::watch_panics();
    let attended = options.is_attended();
    let run = panic::catch_unwind(|| match options.serve {
        true => Ok(tools::serve(options.tools.as_deref())?),
        false => Program::open(options).and_then(Program::run),
    });
    match run.unwrap_or(Err(Failure::Panic)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            ke_log::error!("{failure}");
            let record = crash::write(&failure.to_string(), None);
            if attended {
                let place = record.map(|folder| format!("\n\nA report is in this folder:\n{}", folder.display()));
                ke_platform::show_error(TITLE, &(failure.message() + &place.unwrap_or_default()));
            }
            ExitCode::from(failure.exit_code())
        }
    }
}

/// Folder for what the program writes on this PC alone: logs, crash reports, caches.
fn data_folder() -> io::Result<PathBuf> {
    if cfg!(test) {
        return Ok(env::temp_dir().join(format!("ke-engine-{}", std::process::id())));
    }
    let local = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local).join("kotor-remaster"))
}

/// Several programs may run without a window at once, so they leave the log file to the one with a window.
fn start_log(options: &Options) -> io::Result<()> {
    if options.serve {
        return ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: None, console: true });
    }
    let file = data_folder().map(|folder| folder.join("engine.log"));
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: file.as_deref().ok(), console: true })?;
    file.map(|_| ())
}

/// The window on the thread that made it, and the render thread that draws into it.
///
/// The window's thread only handles messages and never waits for the renderer. What happens to the window goes to the
/// render thread through a channel. The render thread closes the window when it has let go of it.
struct Program {
    window: Window,
    renderer: JoinHandle<Result<(), Failure>>,
}

impl Program {
    fn open(options: Options) -> Result<Self, Failure> {
        let (events, happened) = mpsc::channel();
        let desc = WindowDesc { title: TITLE, size: [1280, 720], full_screen: options.full_screen };
        let window = Window::open(&desc, move |event| {
            // The render thread may have ended. The window closes then, and nobody needs its last events.
            let _ = events.send(event);
        })?;
        let handle = window.handle();
        if let Some(label) = &options.tools {
            tools::listen(label)?;
        }
        let renderer = thread::Builder::new().name("render".into()).spawn(move || {
            let _closes = ClosesWindow(handle);
            let _on_time = run_on_time();
            render::run(handle, &happened, &options)
        })?;
        Ok(Self { window, renderer })
    }

    fn run(self) -> Result<(), Failure> {
        let on_time = run_on_time();
        self.window.run();
        drop(on_time);
        self.renderer.join().unwrap_or(Err(Failure::Panic))
    }
}

/// Has Windows run this thread before those of other programs, so that input and frames come on time.
fn run_on_time() -> Option<OnTime> {
    let on_time = ke_platform::run_on_time();
    on_time.inspect_err(|error| ke_log::warn!("other programs may make the picture stutter: {error}")).ok()
}

/// Closes the window when the render thread ends, whatever the reason.
struct ClosesWindow(WindowHandle);

impl Drop for ClosesWindow {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Clicks the close button at the end, also when the player gives up.
    struct Leaves(WindowHandle);

    impl Drop for Leaves {
        fn drop(&mut self) {
            self.0.click_close();
        }
    }

    /// Sizes of the picture that the render thread has drawn a frame with, as its log tells them.
    fn sizes_drawn() -> Vec<String> {
        ke_log::recent()
            .iter()
            .filter_map(|line| line.split_once("the picture is "))
            .map(|(_, size)| size.into())
            .collect()
    }

    fn wait_until(what: impl Fn() -> bool) {
        let started = Instant::now();
        while !what() {
            assert!(started.elapsed() < Duration::from_secs(20), "drawn so far: {:?}", sizes_drawn());
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Does something to the window that changes its picture and waits for the next frame.
    fn redrawn_after(action: impl FnOnce()) {
        let before = sizes_drawn().len();
        action();
        wait_until(|| sizes_drawn().len() > before);
    }

    /// Windows makes no window much larger than the display, and the one of the checks on GitHub has 1024 by 768 pixels.
    fn drag_to(window: WindowHandle, size: [u32; 2]) {
        window.drag_to(size);
        let expected = format!("{} by {} pixels", size[0], size[1]);
        wait_until(|| sizes_drawn().last() == Some(&expected));
    }

    #[test]
    fn frames_go_on_whatever_happens_to_the_window() {
        ke_log::start(&ke_log::Settings { level: ke_log::Level::Debug, file: None, console: true })
            .expect("no file to open");
        let options = Options { hidden: true, software: true, validate: true, ..Options::default() };
        let program = Program::open(options).expect("a window and a thread");
        let window = program.window.handle();
        let player = thread::spawn(move || {
            let _leaves = Leaves(window);
            redrawn_after(|| ());
            drag_to(window, [900, 500]);
            drag_to(window, [333, 600]);
            redrawn_after(|| {
                window.minimise();
                window.restore();
            });
            redrawn_after(|| window.press_alt_enter());
            window.change_scale(150);
            redrawn_after(|| window.press_alt_enter());
            redrawn_after(|| window.change_scale(300));
            window.drag_to([500, 0]);
            drag_to(window, [640, 480]);
        });
        let drawn = program.run();
        player.join().expect("every change is followed by a frame");
        drawn.expect("no mistake in any frame");
    }
}
