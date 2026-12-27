//! What the program does, from its start over the main menu into a game and back, in steps of 1/60 s.
//!
//! It runs on the thread of the game, or wherever a test or a tool calls it. It never waits for the disk: files are read and
//! written by background threads, and what they bring is taken in at the start of a step.

mod ahead;
mod hearing;
mod jukebox;
mod loading;
mod playlist;
mod saving;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ke_assets::{Assets, Priority, module_assets};
use ke_audio::{Echoes, Setting, SoundInfo};
use ke_formats::{Game, Install, ReadError, ResRef, Screen, Stream, TextureQuality, TwoDa};
use ke_frame::{
    Activity, Command, GraphicsSettings, InterfaceView, LoadingView, MusicChange, Notice, PartyCommand, ProgramCommand,
    ProgramView, Settings, SoundEvent, SoundMode, SoundSettings, StepInput,
};
use ke_game::ambience::heard;
use ke_game::party::figure_of_player;
use ke_game::save::{Header, LoadError, Save, Slot};
use ke_game::{Global, module, saves_itself, snapshot, view};
use ke_graph::Capture;
use ke_jobs::{Background, Requests};
use ke_platform::WindowHandle;
use ke_play::{Files, Journey, PlayError, Session};
use ke_ui::Track;

use crate::exchange::{Moment, Wishes, WorldNow};
use crate::failure::Failure;
use crate::folders::Folders;
use crate::host::STEP;
use crate::installs::Places;
use crate::kept::{Hero, Keeper};
use crate::open_game::OpenGame;
use crate::original;
use crate::pace::Pace;
use crate::speakers::Speakers;
use hearing::Hearing;
use jukebox::Jukebox;
use loading::Hints;
use playlist::Playlist;
use saving::{Place, Shelf};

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
    /// Begin with the look of the Remaster, whatever the player has set.
    pub is_remaster: bool,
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
    /// The saved games of the open game.
    shelf: Option<Shelf>,
    hints: Hints,
    /// What the program wants the game to do in the next step.
    commands: Vec<Command>,
    /// What tools want the program to do in the next step.
    asked: Vec<ProgramCommand>,
    /// How many steps it has made, and when the last one was due.
    steps: u64,
    due: Instant,
    /// The part of the game's next step that has passed.
    time: f32,
    view: Arc<ProgramView>,
    play: Arc<InterfaceView>,
    world: Option<WorldNow>,
    notices: Vec<Notice>,
    /// A saved game waits for the picture of the world.
    photo: Option<SyncSender<Capture>>,
    hearing: Hearing,
    jukebox: Jukebox,
    /// The conversations of the module are decoded while the player already plays, so that none keeps the game waiting when it
    /// begins.
    decoding: Option<Requests<()>>,
    /// What the player comes to next is converted.
    ahead: Option<Requests<()>>,
    /// Another texture pack is opened.
    changing_textures: Option<Requests<()>>,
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
    /// A saved game is read. What was there before stays until it is known to be whole.
    Restoring(Requests<Result<Save, LoadError>>, Box<Stage>),
    /// The files for making a character are read.
    Preparing(Requests<Result<Journey, PlayError>>),
    /// The player makes a character for a new game.
    Creating,
    /// The player has thought better of it, and the files of the main menu take the place of the others.
    Leaving(Requests<Result<(), ReadError>>),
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
            shelf: None,
            hints: Hints::default(),
            commands: Vec::new(),
            asked: Vec::new(),
            steps: 0,
            due: Instant::now(),
            time: 0.0,
            view: Arc::default(),
            play: Arc::default(),
            world: None,
            notices: Vec::new(),
            photo: None,
            hearing: Hearing::default(),
            jukebox: Jukebox::default(),
            decoding: None,
            ahead: None,
            changing_textures: None,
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

    /// The movie that is on: one of the program or one of the running game.
    pub fn movie(&self) -> Option<String> {
        let own = self.view.movie.as_ref().map(|movie| movie.name.clone());
        own.or_else(|| self.play.movie.as_ref().map(|movie| movie.name.to_string()))
    }

    /// The game whose files are open.
    pub fn game(&self) -> Option<&Arc<OpenGame>> {
        self.game.as_ref()
    }

    /// Whether the player has left the program.
    pub fn is_ending(&self) -> bool {
        self.is_ending
    }

    /// Has the next step do something, as if the player had asked for it.
    pub fn ask(&mut self, command: ProgramCommand) {
        self.asked.push(command);
    }

    /// Goes to a module: with the running game, or else with a new one.
    pub fn enter_module(&mut self, module: ResRef, waypoint: String) {
        match self.stage {
            Stage::Playing => self.commands.push(Command::GoToModule { module, waypoint }),
            Stage::Menu => self.begin_game(module),
            _ => {}
        }
    }

    /// Does what a sixtieth of a second brings, and gives what can be seen after it.
    pub fn step(&mut self, wishes: Wishes, due: Instant) -> Result<Moment, Failure> {
        let Wishes {
            movement,
            heading,
            steering,
            mouse,
            commands,
            program,
            sounds,
            hum,
            track,
            is_away,
            is_covered,
            drawn,
        } = wishes;
        self.steps += 1;
        self.due = due;
        // Those who asked for it in an earlier step have handed over the picture of the world by now.
        if let Some(list) = self.shelf.as_mut().and_then(|shelf| shelf.take_list(self.pace)) {
            self.show(|view| view.saves = list);
            if matches!(self.stage, Stage::Menu) {
                self.convert_ahead();
            }
        }
        for command in std::mem::take(&mut self.asked).into_iter().chain(program) {
            self.obey(command);
        }
        self.go_on(StepInput { movement, heading, steering, mouse, commands }, drawn)?;
        self.sounds.extend(sounds.iter().map(|sound| SoundEvent::Interface(sound.0)));
        self.play_music(track);
        self.hearing.set_mode(self.covering_sound(is_away, is_covered), &mut self.sounds);
        self.hearing.set_hum(hum, &mut self.sounds);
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
            photo: self.photo.take(),
        })
    }

    fn obey(&mut self, command: ProgramCommand) {
        match command {
            ProgramCommand::ChooseGame(game) => self.choose(game),
            ProgramCommand::NewGame => self.prepare_creation(),
            ProgramCommand::Load { folder } => self.load(folder),
            ProgramCommand::QuickLoad => {
                if let Some(quick) = self.view.saves.iter().find(|save| save.number == 0) {
                    self.load(quick.folder.clone());
                }
            }
            ProgramCommand::Save { folder, name } => self.save(folder.map_or(Place::New, Place::Old), &name),
            ProgramCommand::QuickSave => self.save(Place::Quick, ""),
            ProgramCommand::DeleteSave { folder } => {
                if let Some(shelf) = &mut self.shelf {
                    shelf.delete(folder);
                }
            }
            ProgramCommand::ToMainMenu => self.leave(),
            ProgramCommand::ChangeSettings(settings) => self.change_settings(*settings),
            ProgramCommand::PlayMovie { name } => self.playlist.add(&name),
            ProgramCommand::EndMovie { number } => self.playlist.end(number),
            ProgramCommand::Quit => {
                self.remember_title();
                self.is_ending = true;
            }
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
            Stage::Restoring(request, before) => {
                if let Some(save) = self.pace.collect(request) {
                    self.stage = std::mem::replace(&mut **before, Stage::Empty);
                    self.restore(save);
                }
            }
            Stage::Preparing(request) => {
                if let Some(journey) = self.pace.collect(request) {
                    self.create(journey);
                }
            }
            Stage::Leaving(request) => {
                if let Some(mounted) = self.pace.collect(request) {
                    if let Err(error) = mounted {
                        ke_log::error!("the main menu has lost its files: {error}");
                    }
                    self.enter_menu(false);
                }
            }
            Stage::Travelling(request) => {
                if let Some(journey) = self.pace.collect(request) {
                    self.arrive(journey);
                }
            }
            Stage::Arriving(_) => self.come_to_life(drawn)?,
            // The world waits for movies.
            Stage::Playing | Stage::Creating if self.playlist.now().is_none() => self.play(input)?,
            Stage::Empty | Stage::Choosing(_) | Stage::Menu | Stage::Playing | Stage::Creating => {}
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
        let before = self.first_settings().graphics.clone();
        let kept = self.keeper.now.of_mut(game.game());
        if !std::mem::replace(&mut kept.knows_original, true) {
            let is_untouched = GraphicsSettings { vertical_sync: true, ..kept.settings.graphics.clone() }
                == GraphicsSettings::default()
                && Settings { graphics: GraphicsSettings::default(), ..kept.settings.clone() } == Settings::default();
            // Until now it was always on, whatever the option said.
            kept.settings.graphics.vertical_sync = true;
            if is_untouched {
                let keymap = ResRef::new("keymap").and_then(|name| TwoDa::read(game.interface.table(name)?).ok());
                original::take_over(&mut kept.settings, game.install.root(), game.game(), keymap.as_ref());
            }
        }
        let mut kept = kept.clone();
        kept.settings.graphics.remaster |= self.wanted.is_remaster;
        self.change_window(&before, &kept.settings.graphics);
        // The sound of the other game ends before a new one begins.
        (self.speakers, self.hearing, self.jukebox) = (None, Hearing::default(), Jukebox::default());
        if !self.wanted.is_silent && self.pace == Pace::Live {
            let speakers = Speakers::start(&game, &kept.settings.sound)?;
            speakers.audio.set(Setting::Echoes(echoes(&kept.settings.sound, game.game())));
            self.speakers = Some(Arc::new(speakers));
        }
        let (movies, has_remaster) = (game.movies.clone(), game.own.is_some());
        let window_sizes = self.window.map(|window| window_sizes(window.display_size())).unwrap_or_default();
        self.show(|view| {
            (view.settings, view.seen_movies, view.movies) = (kept.settings, kept.seen_movies, movies);
            view.window_sizes = window_sizes;
            view.has_remaster = has_remaster;
            (view.known_music, view.title) = (kept.known_music, kept.title.view());
        });
        self.shelf = Some(Shelf::new(&game, &self.workers));
        self.game = Some(Arc::new(game));
        if self.view.settings.graphics.texture_quality < 2 {
            self.change_textures(self.view.settings.graphics.texture_quality);
        }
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
        self.remember_title();
        if self.world.take().is_some() {
            self.sounds.push(SoundEvent::LeaveArea);
        }
        (self.session, self.play) = (Session::default(), Arc::default());
        self.hearing.forget_game();
        self.workers.step_back();
        self.sounds.push(SoundEvent::Music(MusicChange::Loading(None)));
        self.jukebox.set_menu(ResRef::new(music), &mut self.sounds);
        ke_log::info!("the main menu is open");
        self.stage = Stage::Menu;
        self.show(|view| (view.activity, view.loading) = (Activity::Menu, None));
        // At the start the list of saved games is on its way, and it begins with that.
        if !is_start {
            self.convert_ahead();
        }
    }

    /// Keeps what the scene behind the main menu of K2 shows of the game that is played now (K2 0x007b5f50).
    fn remember_title(&mut self) {
        let (Some(Game::K2), Some(now)) = (self.game.as_ref().map(|game| game.game()), &self.world) else { return };
        let world = &self.session.world;
        let title = &mut self.keeper.now.k2.title;
        if let Some(Global::Number(lord)) = world.globals.get("GBL_MAIN_SITH_LORD") {
            title.lord = u8::try_from(*lord).unwrap_or(0);
        }
        if let Some(figure) = figure_of_player(world, &now.content) {
            title.hero = Some(Hero::of(&figure));
        }
        let title = title.view();
        self.show(|view| view.title = title);
    }

    /// The player of K2 knows the music of a planet from now on (K2 0x0079fc40).
    fn learn_music(&mut self, module: ResRef) {
        let planet = loading::planet(module).filter(|_| module.as_str() != "950cor");
        if let (Some(planet), Some(Game::K2)) = (planet, self.game.as_ref().map(|game| game.game())) {
            self.keeper.now.k2.known_music |= 1 << planet;
            let known = self.keeper.now.k2.known_music;
            self.show(|view| view.known_music = known);
        }
    }

    /// Has textures and models converted while nobody waits for anything. Tools and tests are left alone: they shall do the
    /// same in every run.
    fn convert_ahead(&mut self) {
        let (Some(game), Pace::Live) = (&self.game, self.pace) else { return };
        match self.stage {
            Stage::Menu => self.ahead = Some(ahead::from_menu(game, &self.view.saves, &self.workers)),
            Stage::Playing => self.ahead = Some(ahead::from_module(game, &self.session.world, &self.workers)),
            _ => {}
        }
    }

    /// Leaves whatever runs for the main menu.
    fn leave(&mut self) {
        let (Stage::Creating, Some(game)) = (&self.stage, &self.game) else { return self.enter_menu(false) };
        let assets = game.assets.clone();
        let mut mounting = self.workers.requests();
        mounting.ask(move || mount(&assets, Screen::MainMenu));
        self.stage = Stage::Leaving(mounting);
    }

    /// Reads what the player needs to make a character, behind a loading screen of its own (K1 0x006dc3c0).
    fn prepare_creation(&mut self) {
        let (Some(game), Some(name)) = (&self.game, ResRef::new("classsel")) else { return };
        let loading = loading::view(game, name, None);
        self.jukebox.set_menu(None, &mut self.sounds);
        self.sounds.push(SoundEvent::Music(MusicChange::Loading(loading::music(game, name))));
        let (files, assets, seed) = (game.files(), game.assets.clone(), self.seed());
        let mut opening = self.workers.requests();
        self.workers.hurry();
        opening.ask(move || {
            mount(&assets, Screen::CharacterCreation)?;
            Journey::before_the_first_module(files, seed)
        });
        self.stage = Stage::Preparing(opening);
        self.show(|view| view.loading = Some(loading));
    }

    /// Lets the player make a character. When it is done, the world wants to go to the first module.
    fn create(&mut self, journey: Result<Journey, PlayError>) {
        match journey {
            Ok(journey) => {
                self.session.arrive(journey);
                self.observe();
                self.workers.step_back();
                self.sounds.push(SoundEvent::Music(MusicChange::Loading(None)));
                // K1 0x006db8f0. K2 has only one piece for its menus (0x0078e620).
                let music = match self.game.as_ref().map(|game| game.game()) {
                    Some(Game::K2) => "mus_sion",
                    _ => "mus_theme_rep",
                };
                self.jukebox.set_menu(ResRef::new(music), &mut self.sounds);
                self.commands = for_the_game(&self.view.settings);
                self.commands.push(Command::NewCharacter);
                self.stage = Stage::Creating;
                self.show(|view| (view.activity, view.loading) = (Activity::Creating, None));
            }
            Err(error) => {
                ke_log::error!("nobody can make a character: {error}");
                self.enter_menu(false);
            }
        }
    }

    /// Starts a new game in a module.
    fn begin_game(&mut self, module: ResRef) {
        let Some(game) = &self.game else { return };
        let (files, seed) = (game.files(), self.seed());
        self.travel(module, move || Journey::begin(files, module, seed));
    }

    /// Where the chances of a new game begin.
    fn seed(&self) -> u32 {
        match self.pace {
            Pace::Live => SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |time| time.subsec_nanos()),
            Pace::Stepped => 1,
        }
    }

    /// Saves the game as it is now. Nothing waits for the disk.
    fn save(&mut self, place: Place, name: &str) {
        self.remember_title();
        let (Stage::Playing, Some(shelf), Some(now)) = (&self.stage, &mut self.shelf, &self.world) else { return };
        self.photo = Some(shelf.save(place, name, &self.session.world, &now.content));
        self.session.world.campaign.note_save();
    }

    /// Goes on with a saved game, when it can be read.
    fn load(&mut self, folder: String) {
        let (Stage::Playing | Stage::Menu, Some(game)) = (&self.stage, &self.game) else { return };
        let saves = game.saves.clone();
        let mut reading = self.workers.requests();
        reading.ask(move || saves.load(&folder));
        let before = std::mem::replace(&mut self.stage, Stage::Empty);
        self.stage = Stage::Restoring(reading, Box::new(before));
    }

    fn restore(&mut self, save: Result<Save, LoadError>) {
        match (save, &self.game) {
            (Ok(save), Some(game)) => {
                let files = game.files();
                self.travel(saving::module(&save), move || saving::resume(save, files));
            }
            (Err(error), _) => ke_log::error!("the saved game can't be loaded: {error}"),
            (Ok(_), None) => {}
        }
    }

    /// Has a background thread open a module, behind the loading screen.
    fn travel(&mut self, module: ResRef, journey: impl FnOnce() -> Result<Journey, PlayError> + Send + 'static) {
        let Some(game) = &self.game else { return };
        ke_log::info!("the party goes to {module}");
        let is_known = self.session.world.visits.modules.contains_key(&module);
        let hint = self.hints.next(game, module, is_known);
        let loading = loading::view(game, module, hint);
        self.sounds.push(SoundEvent::LeaveArea);
        self.jukebox.set_menu(None, &mut self.sounds);
        self.sounds.push(SoundEvent::Music(MusicChange::Loading(loading::music(game, module))));
        let assets = game.assets.clone();
        let mut opening = self.workers.requests();
        // Now the player waits for them.
        self.workers.hurry();
        opening.ask(move || {
            // Models and textures load while the rest of the module is read.
            let resources = ahead::with_module(assets.layers().game(), module)?;
            let wanted = module_assets(&resources).unwrap_or_default();
            assets.change_layers(|layers| layers.set_game(resources));
            assets.ask_all(&wanted, Priority::Soon);
            journey()
        });
        self.stage = Stage::Travelling(opening);
        self.show(|view| view.loading = Some(loading));
        self.learn_music(module);
    }

    fn arrive(&mut self, journey: Result<Journey, PlayError>) {
        match journey {
            Ok(journey) => {
                self.session.arrive(journey);
                if let (Some(speakers), Some(game)) = (&self.speakers, &self.game) {
                    speakers.audio.set(Setting::Library(Box::new(game.assets.layers().game().clone())));
                }
                if self.session.world.module.stage == module::Stage::Open {
                    // A saved world is in the middle of a visit, so nothing tells the speakers where they are.
                    self.sounds.push(SoundEvent::EnterArea(Box::new(heard(&self.session.world))));
                }
                if let (Pace::Live, Some(content)) = (self.pace, self.session.files().and_then(Files::content)) {
                    let content = content.clone();
                    self.decoding.insert(self.workers.requests()).ask(move || content.decode_conversations());
                }
                self.observe();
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
        let passed = arrival.opened.elapsed().as_secs_f32();
        let is_over =
            self.pace == Pace::Stepped || drawn.is_some_and(|drawn| drawn >= complete) || passed > LONGEST_ARRIVAL;
        let percent = OPENING + (loaded * u64::from(100 - OPENING) / 100) as u8;
        self.show_progress(percent);
        if is_over && self.playlist.now().is_none() {
            self.workers.step_back();
            self.sounds.push(SoundEvent::Music(MusicChange::Loading(None)));
            ke_log::info!("the player sees {}, {passed:.1} s after it was read", self.session.world.module.name);
            self.stage = Stage::Playing;
            self.show(|view| view.loading = None);
            self.commands = for_the_game(&self.view.settings);
            self.convert_ahead();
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
        // After a defeat the time goes slower and slower (K1 0x005f7330). Whatever the player wants meanwhile waits for the next
        // step.
        self.commands.append(&mut input.commands);
        self.time += self.speed();
        if self.time < 1.0 {
            return Ok(());
        }
        self.time -= 1.0;
        input.commands.append(&mut self.commands);
        self.step_world(&input)?;
        self.note_movie();
        if self.session.output().save {
            self.save(Place::Automatic, "");
        }
        let Some(destination) = &self.session.world.destination else { return Ok(()) };
        let (module, movies) = (destination.module, destination.movies.clone());
        let header = self.session.files().and_then(Files::content).and_then(|content| {
            let (world, wants) = (&self.session.world, self.view.settings.gameplay.auto_save);
            saves_itself(world, content, wants).then(|| Header::of(world, content, ""))
        });
        let (Some(mut journey), Some(game)) = (self.session.depart(input), &self.game) else { return Ok(()) };
        let saves = game.saves.clone();
        movies.iter().for_each(|movie| self.playlist.add(movie.as_str()));
        self.travel(module, move || {
            // The world still knows where it goes, so whoever loads it arrives there.
            if let Some(header) = header
                && let Err(error) = saves.save(Slot::Automatic, &header, &[], journey.world())
            {
                ke_log::error!("the game hasn't saved itself: {error}");
            }
            journey.go_on().map(|()| journey)
        });
        Ok(())
    }

    /// Plays what a screen wants to be heard in place of the menu's music.
    fn play_music(&mut self, track: Option<Track>) {
        let Some(game) = &self.game else { return };
        let measure = |name| {
            let (mut length, game) = (self.workers.requests(), game.clone());
            length.ask(move || {
                let file = game.install.find_stream(Stream::Music, name)?.read().ok()?;
                SoundInfo::read(&file).ok().map(|info| info.milliseconds())
            });
            length
        };
        if let Some(ended) = self.jukebox.play(track, measure, self.pace, &mut self.sounds) {
            self.show(|view| view.ended_music = Some(ended));
        }
    }

    /// How fast the time of the game goes, where 1 is as fast as the clock.
    fn speed(&self) -> f32 {
        self.play.ending.map_or(1.0, |ending| ending.speed).clamp(0.05, 1.0)
    }

    /// Remembers the movies that the player sees while playing, which the main menu shows again.
    fn note_movie(&mut self) {
        let (Some(movie), Some(game)) = (&self.play.movie, &self.game) else { return };
        let (name, game) = (movie.name.to_string(), game.game());
        if !self.view.seen_movies.contains(&name) {
            self.keeper.now.of_mut(game).seen_movies.insert(name.clone());
            self.show(|view| {
                view.seen_movies.insert(name);
            });
        }
    }

    fn step_world(&mut self, input: &StepInput) -> Result<(), Failure> {
        self.session.step(input)?;
        let output = self.session.output();
        self.hearing.take_in(&output.sounds, &mut self.sounds);
        self.notices.extend(output.notices.iter().cloned());
        self.observe();
        Ok(())
    }

    /// Notes what can be seen of the world now.
    fn observe(&mut self) {
        let output = self.session.output();
        if let Some(content) = self.session.files().and_then(Files::content) {
            let world = &self.session.world;
            self.play = Arc::new(view(world, content, output));
            self.world = Some(WorldNow {
                since: self.due,
                lasts: STEP.div_f32(self.speed()),
                snapshot: Arc::new(snapshot(world, content)),
                content: Arc::clone(content),
            });
        }
    }

    /// Lets the settings take effect at once and keeps them.
    fn change_settings(&mut self, settings: Settings) {
        let Some(game) = &self.game else { return };
        let game = game.game();
        let old = self.view.settings.clone();
        if let Some(speakers) = &self.speakers
            && old.sound != settings.sound
        {
            speakers.audio.set(Setting::Player(settings.sound.clone()));
            speakers.audio.set(Setting::Echoes(echoes(&settings.sound, game)));
        }
        self.change_window(&old.graphics, &settings.graphics);
        if old.graphics.texture_quality != settings.graphics.texture_quality {
            self.change_textures(settings.graphics.texture_quality);
        }
        self.keeper.now.of_mut(game).settings = settings.clone();
        if old.gameplay != settings.gameplay {
            self.commands = for_the_game(&settings);
        }
        self.show(|view| view.settings = settings);
    }

    fn change_window(&self, old: &GraphicsSettings, new: &GraphicsSettings) {
        let Some(window) = self.window else { return };
        if old.window != new.window {
            window.resize(new.window);
        }
        if old.full_screen != new.full_screen {
            window.cover_display(new.full_screen);
        }
    }

    /// Mounts another texture pack, and loads what is shown again from there. The old textures stay until then.
    fn change_textures(&mut self, quality: u8) {
        let Some(game) = &self.game else { return };
        let quality = match quality {
            0 => TextureQuality::Low,
            1 => TextureQuality::Medium,
            _ => TextureQuality::High,
        };
        let assets = game.assets.clone();
        self.changing_textures.insert(self.workers.requests()).ask(move || {
            let mut resources = assets.layers().game().clone();
            match resources.set_texture_quality(quality) {
                Ok(()) => assets.change_layers(|layers| layers.set_game(resources)),
                Err(error) => ke_log::error!("the textures stay as they are: {error}"),
            }
        });
    }

    /// What may be heard now when something covers the game or takes its place.
    fn covering_sound(&self, is_away: bool, is_covered: bool) -> Option<SoundMode> {
        match self.stage {
            _ if is_away && self.view.settings.sound.mute_in_background => Some(SoundMode::Away),
            _ if self.playlist.now().is_some() || self.play.movie.is_some() => Some(SoundMode::Movie),
            Stage::Playing if is_covered => Some(SoundMode::Screen),
            Stage::Playing if self.play.paused => Some(SoundMode::Paused),
            Stage::Playing => None,
            _ => Some(SoundMode::Screen),
        }
    }

    fn show(&mut self, change: impl FnOnce(&mut ProgramView)) {
        change(Arc::make_mut(&mut self.view));
    }
}

/// Puts the files of a screen into the place of those of the screen before.
fn mount(assets: &Assets, screen: Screen) -> Result<(), ReadError> {
    let mut resources = assets.layers().game().clone();
    resources.mount_screen(screen)?;
    assets.change_layers(|layers| layers.set_game(resources));
    Ok(())
}

/// The settings that change how the game goes. It hears of them by commands, which are part of its recording.
fn for_the_game(settings: &Settings) -> Vec<Command> {
    vec![
        Command::SetDifficulty(settings.gameplay.difficulty),
        Command::SetWalkingInFights(settings.gameplay.movement_in_combat),
        Command::Party(PartyCommand::SetAutoLevelUp(settings.gameplay.auto_level_up)),
    ]
}

/// How rooms echo. The original does it by itself unless a sound card with EAX is there and the player wants that, whose three
/// versions sound the same here. K2 has no page for it.
fn echoes(settings: &SoundSettings, game: Game) -> Echoes {
    let is_rich = game == Game::K1 && settings.environment > 0 && !settings.force_software;
    if is_rich { Echoes::Rich } else { Echoes::Original }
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
