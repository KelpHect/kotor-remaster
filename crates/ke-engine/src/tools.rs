//! What tools can ask of the program: `ke` on the command line, or an agent through `ke mcp`.

use std::time::{Duration, Instant};
use std::{io, thread};

use ke_reflect::{Reflect, commands};
use ke_tools::{Server, Tools};

/// The program as tools see it. A part of the engine joins with its own commands in [`Session::tools`].
struct Session {
    started: Instant,
}

/// Which program this is.
#[derive(Reflect)]
struct About {
    name: String,
    version: String,
    /// How long it has been running.
    #[reflect(unit = "s")]
    running: f32,
}

/// The end of the log.
#[derive(Reflect)]
struct Log {
    /// The oldest first. Each starts with the seconds since the start of the program.
    lines: Vec<String>,
}

#[commands]
impl Session {
    /// Says which program this is, its version, and how long it has been running.
    fn version(&self) -> About {
        About {
            name: env!("CARGO_PKG_NAME").to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            running: self.started.elapsed().as_secs_f32(),
        }
    }

    /// Gives the last lines of the log.
    fn log(
        &self,
        /// How many lines at most.
        #[reflect(default = 50, range = 1..=200)]
        limit: u32,
    ) -> Log {
        let mut lines = ke_log::recent();
        let unwanted = lines.len().saturating_sub(limit as usize);
        lines.drain(..unwanted);
        Log { lines }
    }
}

impl Session {
    fn tools() -> Tools<Self> {
        Tools::new().with_commands(|session| session)
    }

    fn answer(&mut self, server: &Server) {
        let mut tools = Self::tools();
        while server.answer_next(&mut tools, self, Duration::from_secs(1)) {}
    }
}

/// Runs without a window and answers the program that started this one, until that ends.
pub fn serve() -> io::Result<()> {
    let server = Server::on_standard_streams()?;
    Session { started: Instant::now() }.answer(&server);
    Ok(())
}

/// Answers other programs of the same Windows user beside the window, until the program ends.
pub fn listen(label: &str) -> io::Result<()> {
    let server = Server::on_pipe(label)?;
    let answer = move || Session { started: Instant::now() }.answer(&server);
    thread::Builder::new().name("session".into()).spawn(answer)?;
    ke_log::info!("tools can connect with --running={label}");
    Ok(())
}
