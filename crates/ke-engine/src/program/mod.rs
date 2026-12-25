//! What the program does, from its start over the main menu into a game and back, in steps of 1/60 s.
//!
//! It runs on the thread of the game, or wherever a test or a tool calls it. It never waits for the disk: files are read and
//! written by background threads, and what they bring is taken in at the start of a step.

mod loading;
mod playlist;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ke_assets::{Priority, module_assets};
use ke_audio::Setting;
use ke_formats::{Game, Install, ReadError, ResRef};
use ke_frame::{
    Activity, Command, InterfaceView, LoadingView, MusicChange, Notice, PartyCommand, ProgramCommand, ProgramView,
    Settings, SoundEvent, SoundMode, StepInput,
};
use ke_game::{module, snapshot, view};
use ke_jobs::{Background, Requests};
use ke_platform::WindowHandle;
use ke_play::{Files, Journey, PlayError, Session};

use crate::exchange::{Moment, Wishes, WorldNow};
use crate::failure::Failure;
use crate::folders::Folders;
use crate::installs::Places;
use crate::kept::Keeper;
use crate::open_game::OpenGame;
use crate::pace::Pace;
use crate::speakers::Speakers;
use loading::Hints;
use playlist::Playlist;

/// What the command line wants of the program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Folders of installed games. With them no others are looked for.
    pub installs: Vec<PathBuf>,
    /// The game to start when there are both.
    pub game: Option<Game>,
    /// Go to the main menu without the movies before it.
    pub skips_intro: bool,
    /// Play no sound.
    pub is_silent: bool,
    /// Somebody sits in front of the program.
    pub is_attended: bool,
}

/// The program without its window.
#[derive(Debug)]
pub struct Program {
    /// The running game.
    pub session: Session,
    pace: Pace,
    wanted: Wanted,
    folders: Folders,
    workers: Background,
    window: Option<WindowHandle>,
    keeper: Keeper,
    stage: Stage,
    game: Option<Arc<OpenGame>>,
    speakers: Option<Arc<Speakers>>,
    playlist: Playlist,
    hints: Hints,
    /// What the program wants the game to do in the next step.
    commands: Vec<Command>,
    /// How many steps it has made.
    steps: u64,
    view: Arc<ProgramView>,
    play: Arc<InterfaceView>,
    world: Option<WorldNow>,
    notices: Vec<Notice>,
    /// What the speakers were told last.
    mode: SoundMode,
    /// What the next step tells the speakers.
    sounds: Vec<SoundEvent>,
    is_ending: bool,
}

/// How far the program is.
#[derive(Debug)]
enum Stage {
    /// Nothing has begun.
    Start,
    /// There is no game to play, and nobody to tell.
    Empty,
    /// The installed games are looked for.
    Finding(Requests<Vec<Install>>),
    /// A game is opened. When the player still has to choose one, these are all.
    Opening(Requests<Result<OpenGame, ReadError>>, Vec<Install>),
    /// The player chooses one of these.
    Choosing(Vec<Install>),
    Menu,
    /// A module is opened.
    Travelling(Requests<Result<Journey, PlayError>>),
    /// The module comes to life behind the loading screen.
    Arriving(Arrival),
    Playing,
}

/// The time between the opening of a module and the moment when the player sees it.
#[derive(Debug)]
struct Arrival {
    /// When the module was open.
    opened: Instant,
    /// The first step of the program after which everybody was there.
    complete: Option<u64>,
    /// How much was still to be loaded at most.
    most: u32,
}

/// How much of a loading screen's bar is for the files that the game needs. The rest is for models and textures.
const OPENING: u8 = 30;

/// The longest that the player waits for models and textures. Whatever comes later appears in the running game.
const LONGEST_ARRIVAL: f32 = 20.0;

impl Program {
    /// Reads what an earlier run has kept. The first step begins with the rest.
    pub fn new(wanted: Wanted, folders: Folders, pace: Pace, workers: Background) -> Self {
        Self {
            session: Session::default(),
            pace,
            wanted,
            window: None,
            keeper: Keeper::open(folders.settings(), &workers),
            folders,
            stage: Stage::Start,
            game: None,
            speakers: None,
            playlist: Playlist::default(),
            hints: Hints::default(),
            commands: Vec::new(),
            steps: 0,
            view: Arc::default(),
            play: Arc::default(),
            world: None,
            notices: Vec::new(),
            mode: SoundMode::default(),
            sounds: Vec::new(),
            is_ending: false,
            workers,
        }
    }

    /// Lets options change this window.
    pub fn join_window(&mut self, window: WindowHandle) {
        self.window = Some(window);
    }

    /// What the window needs to know before there is a game: the settings of the one that was played last.
    pub fn first_settings(&self) -> &Settings {
        &self.keeper.now.of(self.wanted.game.or(self.keeper.now.game).unwrap_or(Game::K1)).settings
    }

    /// Where the program writes.
    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// The threads for work in the background.
    pub fn workers(&self) -> &Background {
        &self.workers
    }

    /// What the program shows.
    pub fn view(&self) -> &ProgramView {
        &self.view
    }

    /// The game whose files are open.
    pub fn game(&self) -> Option<&Arc<OpenGame>> {
        self.game.as_ref()
    }

    /// Whether the player has left the program.
    pub fn is_ending(&self) -> bool {
        self.is_ending
    }

    /// Does what a sixtieth of a second brings, and gives what can be seen after it.
    pub fn step(&mut self, wishes: Wishes, due: Instant) -> Result<Moment, Failure> {
        let Wishes { movement, heading, commands, program, sounds, is_away, is_covered, drawn } = wishes;
        self.steps += 1;
        for command in program {
            self.obey(command);
        }
        self.go_on(StepInput { movement, heading, commands }, drawn)?;
        self.sounds.extend(sounds.iter().map(|sound| SoundEvent::Interface(sound.0)));
        self.set_mode(is_away, is_covered);
        if let Some(speakers) = &self.speakers {
            speakers.report();
            speakers.audio.step(self.session.world.clock.step(), std::mem::take(&mut self.sounds));
        }
        self.sounds.clear();
        self.keeper.update();
        if self.view.movie.as_ref() != self.playlist.now() {
            Arc::make_mut(&mut self.view).movie = self.playlist.now().cloned();
        }
        Ok(Moment {
            number: self.steps,
            due,
            program: self.view.clone(),
            game: self.game.clone(),
            speakers: self.speakers.clone(),
            play: self.play.clone(),
            world: self.world.clone(),
            notices: std::mem::take(&mut self.notices),
        })
    }

    fn obey(&mut self, command: ProgramCommand) {
        match command {
            ProgramCommand::ChooseGame(game) => self.choose(game),
            ProgramCommand::NewGame => self.begin_game(),
            ProgramCommand::ToMainMenu => self.enter_menu(false),
            ProgramCommand::ChangeSettings(settings) => self.change_settings(*settings),
            ProgramCommand::PlayMovie { name } => self.playlist.add(&name),
            ProgramCommand::EndMovie { number } => self.playlist.end(number),
            ProgramCommand::Quit => self.is_ending = true,
            other => ke_log::warn!("nobody has written {other:?} yet"),
        }
    }

    /// Takes in what the background threads have brought, and lets the game go on.
    fn go_on(&mut self, input: StepInput, drawn: Option<u64>) -> Result<(), Failure> {
        match &mut self.stage {
            Stage::Start => self.stage = Stage::Finding(self.look_for_games()),
            Stage::Finding(request) => {
                if let Some(found) = self.pace.collect(request) {
                    self.begin_with(found)?;
                }
            }
            Stage::Opening(request, all) => {
                if let Some(opened) = self.pace.collect(request) {
                    let all = std::mem::take(all);
                    self.enter(opened?, all)?;
                }
            }
            Stage::Travelling(request) => {
                if let Some(journey) = self.pace.collect(request) {
                    self.arrive(journey);
                }
            }
            Stage::Arriving(_) => self.come_to_life(drawn)?,
            // The world waits for movies.
            Stage::Playing if self.playlist.now().is_none() => self.play(input)?,
            Stage::Empty | Stage::Choosing(_) | Stage::Menu | Stage::Playing => {}
        }
        Ok(())
    }

    fn look_for_games(&self) -> Requests<Vec<Install>> {
        let named = self.wanted.installs.clone();
        let kept: Vec<PathBuf> = self.keeper.now.installs.iter().map(PathBuf::from).collect();
        let mut finding = self.workers.requests();
        finding.ask(move || match named.is_empty() {
            true => Places::of_this_pc(kept).find(),
            false => Places { folders: named, steam: None }.find(),
        });
        finding
    }

    /// Opens the game to play. When the player has to say which one, that is the first: the question has its look.
    fn begin_with(&mut self, mut found: Vec<Install>) -> Result<(), Failure> {
        let wanted = self.wanted.game.or(self.keeper.now.game);
        if let Some(only) = wanted.and_then(|game| found.iter().position(|install| install.game() == game)) {
            found = vec![found.swap_remove(only)];
        } else if let Some(game) = self.wanted.game {
            return self.find_nothing(Some(game));
        }
        let Some(first) = found.first().cloned() else { return self.find_nothing(None) };
        let all = if found.len() > 1 { found } else { Vec::new() };
        self.open(first, all);
        Ok(())
    }

    /// Ends the program, or lets it go on with an empty picture for whoever tests or measures it.
    fn find_nothing(&mut self, game: Option<Game>) -> Result<(), Failure> {
        let failure = Failure::NoGame(game);
        if self.wanted.is_attended {
            return Err(failure);
        }
        ke_log::warn!("{failure}");
        self.stage = Stage::Empty;
        Ok(())
    }

    fn open(&mut self, install: Install, all: Vec<Install>) {
        let mut opening = self.workers.requests();
        let (folders, workers) = (self.folders.clone(), self.workers.clone());
        opening.ask(move || OpenGame::open(install, &folders, &workers));
        self.stage = Stage::Opening(opening, all);
        self.show(|view| view.activity = Activity::Starting);
    }

    fn choose(&mut self, game: Game) {
        let Stage::Choosing(all) = &mut self.stage else { return };
        let Some(chosen) = all.iter().position(|install| install.game() == game) else { return };
        let install = all.swap_remove(chosen);
        if self.game.as_ref().is_some_and(|open| open.game() == game) {
            self.enter_menu(true);
        } else {
            self.open(install, Vec::new());
        }
    }

    /// Goes on with a game that has just been opened.
    fn enter(&mut self, game: OpenGame, all: Vec<Install>) -> Result<(), Failure> {
        let kept = self.keeper.now.of(game.game()).clone();
        // The sound of the other game ends before a new one begins.
        self.speakers = None;
        self.mode = SoundMode::default();
        if !self.wanted.is_silent && self.pace == Pace::Live {
            self.speakers = Some(Arc::new(Speakers::start(&game, &kept.settings.sound)?));
        }
        let movies = game.movies.clone();
        let window_sizes = self.window.map(|window| window_sizes(window.display_size())).unwrap_or_default();
        self.show(|view| {
            (view.settings, view.seen_movies, view.movies) = (kept.settings, kept.seen_movies, movies);
            view.window_sizes = window_sizes;
        });
        self.game = Some(Arc::new(game));
        if all.is_empty() {
            self.enter_menu(true);
        } else {
            self.stage = Stage::Choosing(all);
            self.show(|view| view.activity = Activity::Choosing);
        }
        Ok(())
    }

    /// Opens the main menu. At the start of the program its movies come first (K1 0x00602dc0, K2 0x007813a0).
    fn enter_menu(&mut self, is_start: bool) {
        let Some(game) = &self.game else { return };
        if is_start && !self.wanted.skips_intro {
            let intro = match game.game() {
                Game::K1 => ["leclogo", "biologo", "legal"].as_slice(),
                Game::K2 => &["leclogo", "obsidianent"],
            };
            intro.iter().for_each(|name| self.playlist.add(name));
        }
        // K1 0x005f9af0, K2 0x0078e620.
        let music = match game.game() {
            Game::K1 => "mus_theme_cult",
            Game::K2 => "mus_sion",
        };
        if self.world.take().is_some() {
            self.sounds.push(SoundEvent::LeaveArea);
        }
        (self.session, self.play) = (Session::default(), Arc::default());
        self.workers.step_back();
        self.sounds.push(SoundEvent::Music(MusicChange::Loading(None)));
        self.sounds.push(SoundEvent::Music(MusicChange::Menu(ResRef::new(music))));
        self.stage = Stage::Menu;
        self.show(|view| (view.activity, view.loading) = (Activity::Menu, None));
    }

    /// Starts a new game in the first module.
    fn begin_game(&mut self) {
        let Some(game) = &self.game else { return };
        let first = match game.game() {
            Game::K1 => "end_m01aa",
            Game::K2 => "001ebo",
        };
        let Some(module) = ResRef::new(first) else { return };
        let files = Files::with_texts(game.install.clone(), game.texts.clone());
        let seed = match self.pace {
            Pace::Live => SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |time| time.subsec_nanos()),
            Pace::Stepped => 1,
        };
        self.travel(module, move || Journey::begin(files, module, seed));
    }

    /// Has a background thread open a module, behind the loading screen.
    fn travel(&mut self, module: ResRef, journey: impl FnOnce() -> Result<Journey, PlayError> + Send + 'static) {
        let Some(game) = &self.game else { return };
        let hint = self.hints.next(game, self.session.world.visits.modules.contains_key(&module));
        let loading = loading::view(game, module, hint);
        self.sounds.push(SoundEvent::LeaveArea);
        self.sounds.push(SoundEvent::Music(MusicChange::Menu(None)));
        self.sounds.push(SoundEvent::Music(MusicChange::Loading(loading::music(game, module))));
        let assets = game.assets.clone();
        let mut opening = self.workers.requests();
        // Now the player waits for them.
        self.workers.hurry();
        opening.ask(move || {
            // Models and textures load while the rest of the module is read.
            let mut layers = (*assets.layers()).clone();
            layers.mount_module(module)?;
            let wanted = module_assets(layers.game()).unwrap_or_default();
            assets.mount(layers);
            assets.ask_all(&wanted, Priority::Soon);
            journey()
        });
        self.stage = Stage::Travelling(opening);
        self.show(|view| view.loading = Some(loading));
    }

    fn arrive(&mut self, journey: Result<Journey, PlayError>) {
        match journey {
            Ok(journey) => {
                self.session.arrive(journey);
                if let (Some(speakers), Some(game)) = (&self.speakers, &self.game) {
                    speakers.audio.set(Setting::Library(Box::new(game.assets.layers().game().clone())));
                }
                self.stage = Stage::Arriving(Arrival { opened: Instant::now(), complete: None, most: 0 });
                self.show(|view| view.activity = Activity::Playing);
            }
            Err(error) => {
                ke_log::error!("the game can't go on: {error}");
                self.enter_menu(false);
            }
        }
    }

    /// Lets the module come to life, and then waits until everything can be seen.
    fn come_to_life(&mut self, drawn: Option<u64>) -> Result<(), Failure> {
        if self.session.world.module.stage == module::Stage::Opening {
            self.step_world(&StepInput::default())?;
            return Ok(());
        }
        let Stage::Arriving(arrival) = &mut self.stage else { return Ok(()) };
        let complete = *arrival.complete.get_or_insert(self.steps);
        let waiting = self.game.as_ref().map_or(0, |game| game.assets.usage().waiting);
        arrival.most = arrival.most.max(waiting);
        let loaded = 100 - 100 * u64::from(waiting) / u64::from(arrival.most.max(1));
        let is_over = self.pace == Pace::Stepped
            || drawn.is_some_and(|drawn| drawn >= complete)
            || arrival.opened.elapsed().as_secs_f32() > LONGEST_ARRIVAL;
        let percent = OPENING + (loaded * u64::from(100 - OPENING) / 100) as u8;
        self.show_progress(percent);
        if is_over && self.playlist.now().is_none() {
            self.workers.step_back();
            self.sounds.push(SoundEvent::Music(MusicChange::Loading(None)));
            self.stage = Stage::Playing;
            self.show(|view| view.loading = None);
            self.commands = for_the_game(&self.view.settings);
        }
        Ok(())
    }

    /// Changes the bar of the loading screen, which never goes back.
    fn show_progress(&mut self, percent: u8) {
        if self.view.loading.as_ref().is_some_and(|loading| loading.percent < percent) {
            self.show(|view| {
                if let Some(LoadingView { percent: shown, .. }) = &mut view.loading {
                    *shown = percent;
                }
            });
        }
    }

    /// Makes a step of the game, and leaves the module when the party does.
    fn play(&mut self, mut input: StepInput) -> Result<(), Failure> {
        input.commands.append(&mut self.commands);
        self.step_world(&input)?;
        let Some(destination) = &self.session.world.destination else { return Ok(()) };
        let (module, movies) = (destination.module, destination.movies.clone());
        if let Some(mut journey) = self.session.depart(input) {
            movies.iter().for_each(|movie| self.playlist.add(movie.as_str()));
            self.travel(module, move || journey.go_on().map(|()| journey));
        }
        Ok(())
    }

    fn step_world(&mut self, input: &StepInput) -> Result<(), Failure> {
        self.session.step(input)?;
        let output = self.session.output();
        self.sounds.extend(output.sounds.iter().cloned());
        self.notices.extend(output.notices.iter().cloned());
        if let Some(content) = self.session.files().and_then(Files::content) {
            let world = &self.session.world;
            self.play = Arc::new(view(world, content, output));
            self.world = Some(WorldNow { snapshot: Arc::new(snapshot(world, content)), content: Arc::clone(content) });
        }
        Ok(())
    }

    /// Lets the settings take effect at once and keeps them.
    fn change_settings(&mut self, settings: Settings) {
        let Some(game) = &self.game else { return };
        let old = &self.view.settings;
        if let Some(speakers) = &self.speakers
            && old.sound != settings.sound
        {
            speakers.audio.set(Setting::Player(settings.sound.clone()));
        }
        if let Some(window) = self.window {
            if old.graphics.window != settings.graphics.window {
                window.resize(settings.graphics.window);
            }
            if old.graphics.full_screen != settings.graphics.full_screen {
                window.cover_display(settings.graphics.full_screen);
            }
        }
        self.keeper.now.of_mut(game.game()).settings = settings.clone();
        if old.gameplay != settings.gameplay {
            self.commands = for_the_game(&settings);
        }
        self.show(|view| view.settings = settings);
    }

    /// Tells the speakers what may be heard now.
    fn set_mode(&mut self, is_away: bool, is_covered: bool) {
        let mode = match self.stage {
            _ if is_away => SoundMode::Away,
            _ if self.playlist.now().is_some() => SoundMode::Movie,
            Stage::Playing if is_covered => SoundMode::Screen,
            Stage::Playing if self.play.paused => SoundMode::Paused,
            Stage::Playing => SoundMode::Playing,
            _ => SoundMode::Screen,
        };
        if self.mode != mode {
            self.mode = mode;
            self.sounds.push(SoundEvent::Mode(mode));
        }
    }

    fn show(&mut self, change: impl FnOnce(&mut ProgramView)) {
        change(Arc::make_mut(&mut self.view));
    }
}

/// The settings that change how the game goes. It hears of them by commands, which are part of its recording.
fn for_the_game(settings: &Settings) -> Vec<Command> {
    vec![
        Command::SetDifficulty(settings.gameplay.difficulty),
        Command::Party(PartyCommand::SetAutoLevelUp(settings.gameplay.auto_level_up)),
    ]
}

/// The usual sizes of windows that fit a display of this size.
fn window_sizes(display: [u32; 2]) -> Vec<[u32; 2]> {
    const USUAL: [[u32; 2]; 12] = [
        [800, 600],
        [1024, 768],
        [1280, 720],
        [1280, 960],
        [1366, 768],
        [1600, 900],
        [1600, 1200],
        [1920, 1080],
        [2560, 1080],
        [2560, 1440],
        [3440, 1440],
        [3840, 2160],
    ];
    USUAL.into_iter().filter(|size| size[0] <= display[0] && size[1] <= display[1]).collect()
}
