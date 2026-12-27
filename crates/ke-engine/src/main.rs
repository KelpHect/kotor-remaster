//! The program: from its start over the main menu into a game and back.
//!
//! | Thread | What it does | Files |
//! |---|---|---|
//! | window | handles messages and never waits | this one |
//! | game | what the program does, in steps of 1/60 s | `host.rs`, `program/` |
//! | render | runs the screens and draws, once for every picture | `render.rs`, `painter.rs`, `screens/` |
//! | background | reads and writes files | whatever is handed to `ke_jobs::Background` |
//!
//! `exchange.rs` has what the threads of the game and of the screens hand to each other. The sound has its own threads in
//! `ke-audio` and `ke-platform`. Without a window (`--serve`) game and screens run in step on one thread, as fast as they can.

mod catalogue;
mod crash;
mod cursors;
mod exchange;
mod failure;
mod folders;
mod front;
mod host;
mod installs;
mod kept;
#[cfg(test)]
mod made_up;
mod open_game;
mod options;
mod original;
mod pace;
mod pacing;
mod painter;
mod png;
mod program;
mod render;
mod screens;
mod speakers;

use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::{env, io, panic};

use ke_jobs::Background;
use ke_platform::{OnTime, Window, WindowDesc, WindowHandle};
use ke_tools::Server;

use exchange::Exchange;
use failure::Failure;
use folders::Folders;
use front::Front;
use host::Host;
use options::{Options, USAGE};
use pace::Pace;
use program::Program;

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
    let attended = options.wanted.is_attended;
    let run = panic::catch_unwind(|| {
        let folders = Folders::new(options.data.as_deref())?;
        if let Err(error) = start_log(&options, &folders) {
            ke_log::warn!("no log file: {error}");
        }
        crash::watch(&folders, attended)?;
        match options.serve {
            true => host::serve(&options, &folders),
            false => Threads::start(options, folders).and_then(Threads::run),
        }
    });
    match run.unwrap_or(Err(Failure::Panic)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            ke_log::error!("{failure}");
            let record = crash::write(&failure.to_string(), None);
            if attended {
                crash::tell(&failure.message(), record.as_deref());
            }
            ExitCode::from(failure.exit_code())
        }
    }
}

/// Several programs may run without a window at once, so they leave the log file to the one with a window.
fn start_log(options: &Options, folders: &Folders) -> io::Result<()> {
    let file = if options.serve { None } else { Some(folders.log()) };
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: file.as_deref(), console: true })
}

/// The window on the thread that made it, and the threads of the game and of the screens.
///
/// The window's thread only handles messages. What happens to the window goes to the render thread through a channel, and that
/// closes the window when it has let go of it.
struct Threads {
    window: Window,
    game: JoinHandle<Result<(), Failure>>,
    renderer: JoinHandle<Result<(), Failure>>,
}

impl Threads {
    fn start(options: Options, folders: Folders) -> Result<Self, Failure> {
        let workers = Background::for_this_machine()?;
        let mut program = Program::new(options.wanted.clone(), folders.clone(), Pace::Live, workers.clone());
        let graphics = &program.first_settings().graphics;
        let (events, happened) = mpsc::channel();
        let desc = WindowDesc {
            title: TITLE,
            size: graphics.window,
            full_screen: options.full_screen.unwrap_or(graphics.full_screen),
        };
        let window = Window::open(&desc, move |event| {
            // The render thread may have ended. The window closes then, and nobody needs its last events.
            let _ = events.send(event);
        })?;
        let handle = window.handle();
        program.join_window(handle);
        let server = options.tools.as_deref().map(Server::on_pipe).transpose()?;
        if let Some(label) = &options.tools {
            ke_log::info!("tools can connect with --running={label}");
        }

        let exchange = Arc::<Exchange>::default();
        let shared = exchange.clone();
        let game = thread::Builder::new().name("game".into()).spawn(move || {
            let _ends = EndsWithThread(shared.clone());
            let _on_time = run_on_time();
            Host::beside_window(program, shared).run(server.as_ref())
        })?;
        let renderer = thread::Builder::new().name("render".into()).spawn(move || {
            let _closes = ClosesWindow(handle);
            let _ends = EndsWithThread(exchange.clone());
            let _on_time = run_on_time();
            let front = Front::new(Pace::Live, workers.clone(), [0; 2]);
            render::run(handle, &happened, &exchange, front, &options, &folders, &workers)
        })?;
        Ok(Self { window, game, renderer })
    }

    fn run(self) -> Result<(), Failure> {
        let on_time = run_on_time();
        self.window.run();
        drop(on_time);
        let [game, renderer] = [self.game, self.renderer].map(|thread| thread.join().unwrap_or(Err(Failure::Panic)));
        renderer.and(game)
    }
}

/// Has Windows run this thread before those of other programs, so that input, frames and sounds come on time.
fn run_on_time() -> Option<OnTime> {
    let on_time = ke_platform::run_on_time();
    on_time.inspect_err(|error| ke_log::warn!("other programs may make picture and sound stutter: {error}")).ok()
}

/// Closes the window when the render thread ends, whatever the reason.
struct ClosesWindow(WindowHandle);

impl Drop for ClosesWindow {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Ends the other thread when this one does, whatever the reason.
struct EndsWithThread(Arc<Exchange>);

impl Drop for EndsWithThread {
    fn drop(&mut self) {
        self.0.end();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ke_formats::Game;

    use super::*;
    use crate::program::Wanted;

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
        let folder = made_up::Folder::new("window");
        let wanted = Wanted { installs: vec![folder.with_game(Game::K1)], is_silent: true, ..Wanted::default() };
        let full_screen = Some(false);
        let options =
            Options { wanted, full_screen, hidden: true, software: true, validate: true, ..Options::default() };
        let folders = Folders::new(Some(&folder.0.join("data"))).expect("the folder is named");
        let threads = Threads::start(options, folders).expect("a window and two threads");
        let window = threads.window.handle();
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
        let drawn = threads.run();
        player.join().expect("every change is followed by a frame");
        drawn.expect("no mistake in any frame");
    }
}
