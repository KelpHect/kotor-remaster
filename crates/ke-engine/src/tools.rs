//! What tools can ask of the program: `ke` on the command line, or an agent through `ke mcp`.

use std::time::{Duration, Instant};
use std::{io, thread};

use ke_assets::AssetDesk;
use ke_play::Session;
use ke_reflect::{Reflect, commands};
use ke_tools::{Server, Tools};

/// The program as tools see it. A part of the engine joins with its own commands in [`Program::tools`]. One that belongs
/// to another thread joins as a handle that asks that thread and waits for its answer.
struct Program {
    started: Instant,
    session: Session,
    assets: AssetDesk,
    /// Whether the program shall end.
    done: bool,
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
impl Program {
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

    /// Ends a program that was started without a window.
    fn quit(&mut self) {
        self.done = true;
    }
}

impl Program {
    fn new() -> Self {
        let store = crate::data_folder().ok().map(|folder| folder.join("assets"));
        Self { started: Instant::now(), session: Session::default(), assets: AssetDesk::new(store), done: false }
    }

    fn tools() -> Tools<Self> {
        Tools::new()
            .with_commands(|program: &mut Self| program)
            .with_commands(|program| &mut program.session)
            .with_commands(|program| &mut program.assets)
            .with_target("world", |program| &mut program.session.world, |world| world.objects.rebuild())
    }

    /// Answers calls until nobody can call any more or a call has asked for the end.
    fn answer(mut self, server: &Server) {
        let mut tools = Self::tools();
        while !self.done && server.answer_next(&mut tools, &mut self, Duration::from_secs(1)) {}
    }
}

/// Runs without a window. Answers the program that started this one until that ends, or, with a label, other programs of
/// the same Windows user until one says `quit`.
pub fn serve(label: Option<&str>) -> io::Result<()> {
    let server = label.map_or_else(Server::on_standard_streams, Server::on_pipe)?;
    Program::new().answer(&server);
    Ok(())
}

/// Answers other programs of the same Windows user beside the window, until the program ends.
pub fn listen(label: &str) -> io::Result<()> {
    let server = Server::on_pipe(label)?;
    thread::Builder::new().name("session".into()).spawn(move || Program::new().answer(&server))?;
    ke_log::info!("tools can connect with --running={label}");
    Ok(())
}
