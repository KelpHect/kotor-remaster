//! What tools can ask of the program: `ke` on the command line, or an agent through `ke mcp`.

use std::fmt::Display;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{io, thread};

use ke_formats::{Install, ResRef};
use ke_frame::StepInput;
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object};
use ke_game::{Content, Output, World, module, step};
use ke_reflect::{CommandError, Deadline, Reflect, commands};
use ke_tools::{Server, Tools};

/// The program as tools see it. A part of the engine joins with its own commands in [`Session::tools`]. One that belongs
/// to another thread joins as a handle that asks that thread and waits for its answer.
struct Session {
    started: Instant,
    /// The game that was opened last.
    game: Option<Files>,
    /// Its world. There is nothing in it before a game is opened.
    world: World,
    /// Whether the program shall end.
    done: bool,
}

/// The files of a game that the world needs.
struct Files {
    install: Install,
    module: ResRef,
    /// The files of that module, together with those of the whole game.
    content: Content,
}

impl Files {
    fn read(install: Install, module: ResRef) -> Result<Self, CommandError> {
        let content = Self::content(&install, module)?;
        Ok(Self { install, module, content })
    }

    fn content(install: &Install, module: ResRef) -> Result<Content, CommandError> {
        let mut resources = install.resources().clone();
        resources.mount_module(module, None).map_err(refused)?;
        let texts = install.talk_table().map_err(refused)?;
        Content::read(install.game(), Arc::new(texts), &resources).map_err(refused)
    }

    /// The files for a module. They are read again when the party has gone elsewhere, or came back with `undo`.
    fn of(&mut self, module: ResRef) -> Result<&Content, CommandError> {
        if self.module != module {
            (self.content, self.module) = (Self::content(&self.install, module)?, module);
        }
        Ok(&self.content)
    }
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

/// The state of the game after some steps.
#[derive(Reflect)]
struct State {
    /// The module in which the party is.
    module: ResRef,
    /// How many steps of 1/60 s were made. Fewer than asked for when the time of the call was over.
    steps: u32,
    /// Stands for the whole state: two games with the same one have gone the same way.
    hash: String,
    /// Scripts that ended with a fault, and why. The first ten.
    faults: Vec<String>,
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

    /// Starts a new campaign in a module of an installed game. The world is then the target `world`.
    fn open(
        &mut self,
        /// The folder of the installed game. It is only read.
        folder: String,
        /// The module, such as `end_m01aa`.
        module: ResRef,
        /// The same seed gives the same campaign.
        #[reflect(default = 1)]
        seed: u32,
    ) -> Result<State, CommandError> {
        let files = Files::read(Install::open(folder).map_err(refused)?, module)?;
        let mut world = World::new(seed);
        module::begin(&mut world, &files.content);
        module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
        module::open(&mut world, &files.content, &Destination::entry(module)).map_err(refused)?;
        (self.game, self.world) = (Some(files), world);
        Ok(self.state(0, Vec::new()))
    }

    /// Lets the game go on for some steps, also into other modules. Nobody touches the controls.
    fn advance(
        &mut self,
        /// How many. Each takes 1/60 s of the game's time.
        #[reflect(range = 1..=1_000_000, default = 60)]
        steps: u32,
        deadline: Deadline,
    ) -> Result<State, CommandError> {
        let files = self.game.as_mut().ok_or("no game is open; `open` starts one")?;
        let world = &mut self.world;
        let mut output = Output::default();
        let mut faults = Vec::new();
        let mut made = 0;
        while made < steps && !deadline.is_over() {
            let content = files.of(world.module.name)?;
            step(world, content, &StepInput::default(), &mut output);
            faults.extend(output.failed.iter().take(10 - faults.len()).map(ToString::to_string));
            made += 1;
            if let Some(destination) = world.destination.clone() {
                module::open(world, files.of(destination.module)?, &destination).map_err(refused)?;
            }
        }
        Ok(self.state(made, faults))
    }

    /// Ends a program that was started without a window.
    fn quit(&mut self) {
        self.done = true;
    }
}

fn refused(error: impl Display) -> CommandError {
    CommandError::Refused(error.to_string())
}

impl Session {
    fn new() -> Self {
        Self { started: Instant::now(), game: None, world: World::new(1), done: false }
    }

    fn tools() -> Tools<Self> {
        Tools::new().with_commands(|session| session).with_target(
            "world",
            |session: &mut Self| &mut session.world,
            |world| world.objects.rebuild(),
        )
    }

    fn state(&self, steps: u32, faults: Vec<String>) -> State {
        State { module: self.world.module.name, steps, hash: format!("{:016x}", self.world.hash()), faults }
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
    Session::new().answer(&server);
    Ok(())
}

/// Answers other programs of the same Windows user beside the window, until the program ends.
pub fn listen(label: &str) -> io::Result<()> {
    let server = Server::on_pipe(label)?;
    thread::Builder::new().name("session".into()).spawn(move || Session::new().answer(&server))?;
    ke_log::info!("tools can connect with --running={label}");
    Ok(())
}
