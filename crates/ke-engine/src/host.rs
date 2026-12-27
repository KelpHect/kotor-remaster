//! The thread of the game: makes its steps when they are due, and does what tools ask for between two of them.

use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ke_assets::AssetDesk;
use ke_formats::ResRef;
use ke_frame::ProgramCommand;
use ke_graph::Picture;
use ke_math::Vec2;
use ke_platform::{Event, Key, Pad, PadKey};
use ke_reflect::{CommandError, Deadline, Reflect, commands};
use ke_render::RemasterSettings;
use ke_render::water::WaterDesk;
use ke_tools::{Server, Tools};

use crate::exchange::{Exchange, Moments, Wishes};
use crate::failure::Failure;
use crate::folders::Folders;
use crate::front::{Front, LONGEST_WAIT};
use crate::open_game::OpenGame;
use crate::options::Options;
use crate::pace::Pace;
use crate::painter::Painter;
use crate::png;
use crate::program::Program;
use crate::render::open_device;
use crate::screens::Glance;

/// How long a step of the game is: 1/60 s.
pub const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// How many steps are made at once at most, to catch up. After a longer delay the game runs slower instead of standing still.
const MOST_STEPS: u32 = 4;

/// The program as tools see it. A part of the engine joins with its own commands in [`Host::tools`].
pub struct Host {
    pub program: Program,
    assets: AssetDesk,
    water: WaterDesk,
    /// How the Remaster looks, and what the screens know of it.
    remaster: RemasterSettings,
    shown_remaster: RemasterSettings,
    /// The game and the module whose content the tools were shown last.
    shown: Option<(Arc<OpenGame>, ResRef)>,
    link: Link,
    started: Instant,
    /// When the next step is due.
    due: Instant,
    /// Why the program can't go on.
    failure: Option<Failure>,
    is_over: bool,
}

/// The way to the screens.
enum Link {
    /// They run in step with the game, because nobody looks at them.
    Here(Box<Studio>),
    /// The render thread runs them.
    There(Arc<Exchange>),
}

/// The screens of a program without a window, and what it takes to make a picture of them all the same.
struct Studio {
    front: Front,
    moments: Moments,
    options: Options,
    painter: Option<(ke_gpu::Device, Painter)>,
}

/// Which program this is.
#[derive(Debug, Reflect)]
struct About {
    name: String,
    version: String,
    /// How long it has been running.
    #[reflect(unit = "s")]
    running: f32,
}

/// The end of the log.
#[derive(Debug, Reflect)]
struct Log {
    /// The oldest first. Each starts with the seconds since the start of the program.
    lines: Vec<String>,
}

/// What the player sees of the screens.
#[derive(Debug, Reflect)]
struct ScreensNow {
    /// The layouts of the open screens, the lowest first.
    open: Vec<String>,
    /// The movie that covers them.
    movie: Option<String>,
    /// The controls of the topmost screen, from the top to the bottom.
    controls: Vec<ControlNow>,
}

/// A control in words.
#[derive(Debug, Reflect)]
struct ControlNow {
    /// Its name in the layout. The rows of a list have that of the list.
    tag: String,
    /// What it is, such as a button.
    role: String,
    /// What it is called.
    name: String,
    /// What it is set to.
    value: Option<String>,
    /// Whether it is on, for things that can be.
    is_on: Option<bool>,
    /// Whether the keys act on it.
    is_active: bool,
    /// Whether it can't be used now.
    is_disabled: bool,
    /// Its upper left corner on the display, its width and its height.
    #[reflect(unit = "px")]
    place: [f32; 4],
}

/// The saved games of the open game.
#[derive(Debug, Reflect)]
struct SavedGames {
    games: Vec<SavedGame>,
}

#[derive(Debug, Reflect)]
struct SavedGame {
    folder: String,
    /// What the player calls it.
    name: String,
    /// The planet and the place.
    area: String,
    /// How long it has been played.
    #[reflect(unit = "s")]
    played: u32,
}

/// How many steps it takes until a module is there, when nothing waits for a clock.
const ARRIVAL: u32 = 30;

/// A picture in a file.
#[derive(Debug, Reflect)]
struct PictureFile {
    file: String,
    width: u32,
    height: u32,
}

/// How evenly the pictures come.
#[derive(Debug, Reflect)]
struct FrameTimes {
    text: String,
}

impl Host {
    /// A program whose screens another thread runs.
    pub fn beside_window(program: Program, exchange: Arc<Exchange>) -> Self {
        Self::new(program, Link::There(exchange))
    }

    /// A program without a window, as large as `size`.
    pub fn without_window(program: Program, options: Options, size: [u32; 2]) -> Self {
        let front = Front::new(Pace::Stepped, program.workers().clone(), size);
        let studio = Studio { front, moments: Moments::first(Instant::now()), options, painter: None };
        Self::new(program, Link::Here(Box::new(studio)))
    }

    fn new(program: Program, link: Link) -> Self {
        let now = Instant::now();
        let assets = AssetDesk::new(Some(program.folders().assets()));
        Self {
            program,
            assets,
            water: WaterDesk::default(),
            remaster: RemasterSettings::default(),
            shown_remaster: RemasterSettings::default(),
            shown: None,
            link,
            started: now,
            due: now,
            failure: None,
            is_over: false,
        }
    }

    fn tools() -> Tools<Self> {
        Tools::new()
            .with_commands(|host: &mut Self| host)
            .with_commands(|host| &mut host.program.session)
            .with_commands(|host| &mut host.assets)
            .with_commands(|host| &mut host.water)
            .with_target("remaster", |host| &mut host.remaster, |_| ())
            .with_target("world", |host| host.program.session.world_for_tools(), |world| world.objects.rebuild())
    }

    /// Runs beside a window until the player leaves the program or it can't go on.
    pub fn run(mut self, server: Option<&Server>) -> Result<(), Failure> {
        let mut tools = Self::tools();
        while !self.is_over() {
            self.catch_up();
            if let Some(server) = server {
                server.answer_waiting(&mut tools, &mut self);
            }
            thread::sleep(self.due.saturating_duration_since(Instant::now()));
        }
        self.failure.map_or(Ok(()), Err)
    }

    /// Runs without a window. Time goes on only when a command says so. Ends when nobody can give one any more.
    pub fn serve(mut self, server: &Server) -> Result<(), Failure> {
        let mut tools = Self::tools();
        while !self.is_over() && server.answer_next(&mut tools, &mut self, Duration::from_secs(1)) {}
        self.failure.map_or(Ok(()), Err)
    }

    fn is_over(&self) -> bool {
        let has_no_window = matches!(&self.link, Link::There(exchange) if exchange.is_over());
        self.is_over || self.failure.is_some() || self.program.is_ending() || has_no_window
    }

    /// Makes the steps that are due.
    fn catch_up(&mut self) {
        for _ in 0..MOST_STEPS {
            if Instant::now() < self.due || self.is_over() {
                return;
            }
            self.step();
        }
        self.due = self.due.max(Instant::now());
    }

    /// Makes one step of the program.
    pub fn step(&mut self) {
        let wishes = match &mut self.link {
            Link::Here(studio) => studio.frame(),
            Link::There(exchange) => exchange.take_wishes(),
        };
        match self.program.step(wishes, self.due) {
            Ok(moment) => match &mut self.link {
                Link::Here(studio) => studio.moments.push(moment),
                Link::There(exchange) => exchange.publish(moment),
            },
            Err(failure) => self.failure = Some(failure),
        }
        self.show_content();
        self.show_remaster();
        self.due += STEP;
    }

    /// Lets the tools for content look at that of the program, whenever it has opened other content.
    fn show_content(&mut self) {
        let Some(game) = self.program.game() else { return };
        let world = &self.program.session.world;
        let module = world.module.name;
        if self.shown.as_ref().is_none_or(|(shown, old)| !Arc::ptr_eq(shown, game) || *old != module) {
            let named = |name: ResRef| Some(name).filter(|name| !name.is_empty());
            self.assets.show(game.assets.clone(), named(module));
            self.water.show(game.assets.clone(), named(world.area.name));
            self.shown = Some((game.clone(), module));
        }
    }

    /// Hands on what tools have changed about the look of the Remaster.
    fn show_remaster(&mut self) {
        if self.remaster != self.shown_remaster {
            let settings = self.remaster.clone();
            self.shown_remaster.clone_from(&settings);
            let show = move |front: &mut Front| front.remaster = settings;
            match &mut self.link {
                Link::Here(studio) => show(&mut studio.front),
                Link::There(exchange) => exchange.ask(show),
            }
        }
    }

    /// Lets time go on for some steps in a command: as fast as possible without a window, or else with the clock.
    fn go_on(&mut self, steps: u32, deadline: Deadline) {
        for _ in 0..steps {
            if deadline.is_over() || self.is_over() {
                return;
            }
            if matches!(self.link, Link::There(_)) {
                self.due = self.due.max(Instant::now());
                thread::sleep(self.due.saturating_duration_since(Instant::now()));
            }
            self.step();
        }
    }

    /// Does something with the screens, on the thread that runs them, and gives the result.
    fn ask<R: Send + 'static>(
        &mut self,
        question: impl FnOnce(&mut Front) -> R + Send + 'static,
    ) -> Result<R, CommandError> {
        match &mut self.link {
            Link::Here(studio) => Ok(question(&mut studio.front)),
            Link::There(exchange) => {
                let (answer, answered) = mpsc::sync_channel(1);
                exchange.ask(move |front| drop(answer.send(question(front))));
                answered
                    .recv_timeout(LONGEST_WAIT)
                    .map_err(|_| CommandError::Refused("the render thread doesn't answer".into()))
            }
        }
    }

    fn take_picture(&mut self) -> Result<Picture, CommandError> {
        let copy = match &mut self.link {
            Link::Here(studio) => studio.paint().map_err(|failure| CommandError::Refused(failure.to_string()))?,
            Link::There(exchange) => {
                let (answer, answered) = mpsc::sync_channel(1);
                exchange.ask(move |front| front.wants_picture = Some(answer));
                answered
                    .recv_timeout(LONGEST_WAIT)
                    .map_err(|_| CommandError::Refused("the window draws nothing now".into()))?
            }
        };
        copy.wait().map_err(|error| CommandError::Refused(error.to_string()))
    }
}

impl Studio {
    /// Runs the screens for a step.
    fn frame(&mut self) -> Wishes {
        let (seconds, size, moments) = (STEP.as_secs_f32(), self.front.size, self.moments.take());
        let renderer = self.painter.as_ref().and_then(|(_, painter)| painter.renderer());
        let glance = Glance { events: &[], pad: None, now: None, seconds, size, moments: &moments, renderer };
        let wishes = self.front.screens.frame(&glance);
        // Without a painter saved games have no pictures. It takes a while to get one, so nobody does it for that.
        if let Some((_, painter)) = &mut self.painter {
            for photo in moments.photos {
                match painter.photograph(&self.front.screens.seen(), size) {
                    Ok(copy) => copy.into_iter().for_each(|copy| drop(photo.try_send(copy))),
                    Err(failure) => ke_log::error!("no picture for a saved game: {failure}"),
                }
            }
        }
        wishes
    }

    /// Draws what the window would show.
    fn paint(&mut self) -> Result<ke_graph::Capture, Failure> {
        let (device, painter) = match &mut self.painter {
            Some(ready) => ready,
            none => {
                // The graphics card belongs to those who asked for it: a program without a window draws on the processor.
                let device = open_device(&Options { software: true, ..self.options.clone() }, None)?;
                let painter = Painter::new(&device, ke_gpu::Format::Bgra8Unorm)?;
                none.insert((device, painter))
            }
        };
        let [width, height] = self.front.size;
        let desc = ke_gpu::TextureDesc {
            name: "picture",
            format: ke_gpu::Format::Bgra8Unorm,
            width,
            height,
            clear: [0.0, 0.0, 0.0, 1.0],
            usage: ke_gpu::TextureUsage::RENDER_TARGET,
            ..Default::default()
        };
        let image = device.create_texture(&desc)?;
        let seen = self.front.screens.seen();
        // The first picture brings to the card what is loaded, and asks for the rest.
        painter.paint(&seen, &self.front.remaster, &image, false)?;
        if let Some(game) = seen.game {
            game.assets.wait(LONGEST_WAIT);
        }
        let copy = painter.paint(&seen, &self.front.remaster, &image, true)?;
        Ok(copy.expect("a copy was asked for"))
    }
}

/// A button of a controller by the name that it has on most of them.
fn pad_key(name: &str) -> Option<PadKey> {
    Some(match name {
        "A" => PadKey::A,
        "B" => PadKey::B,
        "X" => PadKey::X,
        "Y" => PadKey::Y,
        "Start" => PadKey::Start,
        "Back" => PadKey::Back,
        "LB" => PadKey::LeftShoulder,
        "RB" => PadKey::RightShoulder,
        "LS" => PadKey::LeftStick,
        "RS" => PadKey::RightStick,
        "Up" => PadKey::Up,
        "Down" => PadKey::Down,
        "Left" => PadKey::Left,
        "Right" => PadKey::Right,
        _ => return None,
    })
}

#[commands]
impl Host {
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

    /// Ends the program.
    fn quit(&mut self) {
        self.is_over = true;
    }

    /// Lets time go on, and then says which screens are open, what is on the topmost one, and which movie covers them.
    fn screens(
        &mut self,
        /// For how many steps of 1/60 s first.
        #[reflect(default = 1, range = 0..=1_000_000)]
        steps: u32,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        self.go_on(steps, deadline);
        if let Some(failure) = &self.failure {
            return Err(failure.to_string().into());
        }
        let movie = self.program.movie();
        let (open, nodes) = self.ask(|front| (front.screens.open_layouts(), front.screens.describe()))?;
        let controls = nodes.into_iter().map(|node| {
            let size = node.place.max - node.place.min;
            ControlNow {
                tag: node.tag,
                role: format!("{:?}", node.role).to_ascii_lowercase(),
                name: node.name,
                value: node.value,
                is_on: node.is_on,
                is_active: node.is_active,
                is_disabled: node.is_disabled,
                place: [node.place.min.x, node.place.min.y, size.x, size.y],
            }
        });
        Ok(ScreensNow { open, movie, controls: controls.collect() })
    }

    /// Clicks a control of the topmost screen, or a row of a list.
    fn press(
        &mut self,
        /// The name of the control in the layout, such as `BTN_OPTIONS`. `screens` lists them.
        tag: String,
        /// The row, for a list. The first is 0.
        #[reflect(default)]
        row: Option<u32>,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        self.ask(move |front| front.screens.press(&tag, row))??;
        self.screens(3, deadline)
    }

    /// Presses a key and lets go of it again.
    fn key(
        &mut self,
        /// Its DirectInput scan code: 1 is Escape, 28 Enter, 57 the space bar, 17, 31, 30 and 32 are W, S, A and D.
        code: u8,
        /// For how many steps of 1/60 s it is down.
        #[reflect(default = 1, range = 1..=100_000)]
        steps: u32,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        self.ask(move |front| front.screens.make_up(Event::KeyDown(Key(code))))?;
        self.go_on(steps, deadline);
        self.ask(move |front| front.screens.make_up(Event::KeyUp(Key(code))))?;
        self.screens(2, deadline)
    }

    /// Holds buttons and sticks of a game controller for a while and lets go of them again. It stays connected.
    fn controller(
        &mut self,
        /// The buttons, with spaces between them: A B X Y Start Back LB RB LT RT LS RS Up Down Left Right.
        #[reflect(default)]
        buttons: String,
        /// Where the left stick is: how far to the right and how far up, from -1 to 1.
        #[reflect(default)]
        stick: Vec2,
        /// The same for the right stick, which turns the camera.
        #[reflect(default)]
        looking: Vec2,
        /// For how many steps of 1/60 s.
        #[reflect(default = 1, range = 1..=100_000)]
        steps: u32,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        let mut keys = Vec::new();
        let mut triggers = [0.0; 2];
        for button in buttons.split_whitespace() {
            match button {
                "LT" => triggers[0] = 1.0,
                "RT" => triggers[1] = 1.0,
                _ => keys.push(pad_key(button).ok_or_else(|| format!("a controller has no button {button}"))?),
            }
        }
        let mut pad = Pad::holding(&keys);
        (pad.triggers, pad.left_stick, pad.right_stick) = (triggers, stick.to_array(), looking.to_array());
        self.ask(move |front| front.screens.make_up_pad(Some(pad)))?;
        self.go_on(steps, deadline);
        self.ask(|front| front.screens.make_up_pad(Some(Pad::default())))?;
        self.screens(2, deadline)
    }

    /// Goes to a module: with the running game, or else with a new one. Without a window it is there when the answer comes.
    fn enter(
        &mut self,
        /// The module, such as `tar_m02aa`.
        module: ResRef,
        /// The tag of the waypoint to arrive at. Without one it is the entry of the module.
        #[reflect(default)]
        waypoint: String,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        self.program.enter_module(module, waypoint);
        self.screens(ARRIVAL, deadline)
    }

    /// Saves the running game, and lists all saved games.
    fn save_game(
        &mut self,
        /// What to call it.
        #[reflect(default)]
        name: String,
        /// The folder of a saved game to replace. Without one it is a new one.
        #[reflect(default)]
        folder: Option<String>,
        deadline: Deadline,
    ) -> Result<SavedGames, CommandError> {
        self.program.ask(ProgramCommand::Save { folder, name });
        self.saved_games(deadline)
    }

    /// Goes on with a saved game.
    fn load_game(
        &mut self,
        /// Its folder, as `saved_games` lists it.
        folder: String,
        deadline: Deadline,
    ) -> Result<ScreensNow, CommandError> {
        self.program.ask(ProgramCommand::Load { folder });
        self.screens(ARRIVAL, deadline)
    }

    /// Lists the saved games.
    fn saved_games(&mut self, deadline: Deadline) -> Result<SavedGames, CommandError> {
        self.go_on(ARRIVAL, deadline);
        let games = self.program.view().saves.iter().map(|save| SavedGame {
            folder: save.folder.clone(),
            name: save.name.clone(),
            area: save.area.clone(),
            played: save.played,
        });
        Ok(SavedGames { games: games.collect() })
    }

    /// Writes what the window shows to a PNG file. Without a window it is drawn on the processor.
    fn window_picture(
        &mut self,
        /// The file. An existing one is replaced.
        file: String,
    ) -> Result<PictureFile, CommandError> {
        let picture = self.take_picture()?;
        let (width, height) = (picture.size.width, picture.size.height);
        let rgb = picture.texels.as_chunks::<4>().0.iter().flat_map(|[blue, green, red, _]| [*red, *green, *blue]);
        png::write(file.as_ref(), [width, height], &rgb.collect::<Vec<u8>>())
            .map_err(|error| CommandError::Refused(format!("{file}: {error}")))?;
        Ok(PictureFile { file, width, height })
    }

    /// Says how evenly the pictures came to the display since somebody asked last, and how long the work on them took.
    fn frame_times(&mut self) -> Result<FrameTimes, CommandError> {
        Ok(FrameTimes { text: self.ask(|front| std::mem::take(&mut front.timeline).to_string())? })
    }
}

/// Runs the program without a window. Answers the program that started this one until that ends, or, with a label, other
/// programs of the same Windows user until one says `quit`.
pub fn serve(options: &Options, folders: &Folders) -> Result<(), Failure> {
    let server = options.tools.as_deref().map_or_else(Server::on_standard_streams, Server::on_pipe)?;
    let workers = ke_jobs::Background::for_this_machine()?;
    let program = Program::new(options.wanted.clone(), folders.clone(), Pace::Stepped, workers);
    let size = program.first_settings().graphics.window;
    Host::without_window(program, options.clone(), size).serve(&server)
}

#[cfg(test)]
mod tests;
