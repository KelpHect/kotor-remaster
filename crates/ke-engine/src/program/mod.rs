//! What the program does, from its start over the main menu into a game and back, in steps of 1/60 s.
//!
//! It runs on the thread of the game, or wherever a test or a tool calls it. It never waits for the disk: files are read and
//! written by background threads, and what they bring is taken in at the start of a step.

mod playlist;

use std::path::PathBuf;
use std::sync::Arc;

use ke_audio::Setting;
use ke_formats::{Game, Install, ReadError, ResRef};
use ke_frame::{Activity, MusicChange, ProgramCommand, ProgramView, Settings, SoundEvent, SoundMode};
use ke_jobs::{Background, Requests};
use ke_platform::WindowHandle;
use ke_play::Session;

use crate::exchange::{Moment, Wishes};
use crate::failure::Failure;
use crate::folders::Folders;
use crate::installs::Places;
use crate::kept::Keeper;
use crate::open_game::OpenGame;
use crate::pace::Pace;
use crate::speakers::Speakers;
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
    view: Arc<ProgramView>,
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
}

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
            view: Arc::default(),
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

    /// Whether the player has left the program.
    pub fn is_ending(&self) -> bool {
        self.is_ending
    }

    /// Does what a sixtieth of a second brings, and gives what can be seen after it.
    pub fn step(&mut self, wishes: Wishes) -> Result<Moment, Failure> {
        for command in wishes.program {
            self.obey(command);
        }
        self.go_on()?;
        self.sounds.extend(wishes.sounds.iter().map(|sound| SoundEvent::Interface(sound.0)));
        self.set_mode(wishes.is_away);
        if let Some(speakers) = &self.speakers {
            speakers.report();
            speakers.audio.step(0, std::mem::take(&mut self.sounds));
        }
        self.sounds.clear();
        self.keeper.update();
        if self.view.movie.as_ref() != self.playlist.now() {
            Arc::make_mut(&mut self.view).movie = self.playlist.now().cloned();
        }
        Ok(Moment {
            game: self.game.clone(),
            speakers: self.speakers.clone(),
            program: self.view.clone(),
            play: Arc::default(),
        })
    }

    fn obey(&mut self, command: ProgramCommand) {
        match command {
            ProgramCommand::ChooseGame(game) => self.choose(game),
            ProgramCommand::ChangeSettings(settings) => self.change_settings(*settings),
            ProgramCommand::PlayMovie { name } => self.playlist.add(&name),
            ProgramCommand::EndMovie { number } => self.playlist.end(number),
            ProgramCommand::Quit => self.is_ending = true,
            other => ke_log::warn!("nobody has written {other:?} yet"),
        }
    }

    /// Takes in what the background threads have brought.
    fn go_on(&mut self) -> Result<(), Failure> {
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
            Stage::Empty | Stage::Choosing(_) | Stage::Menu => {}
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
        self.stage = Stage::Menu;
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
        self.sounds.push(SoundEvent::Music(MusicChange::Menu(ResRef::new(music))));
        self.show(|view| view.activity = Activity::Menu);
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
        self.show(|view| view.settings = settings);
    }

    /// Tells the speakers what may be heard now.
    fn set_mode(&mut self, is_away: bool) {
        let mode = if is_away {
            SoundMode::Away
        } else if self.playlist.now().is_some() {
            SoundMode::Movie
        } else {
            SoundMode::Screen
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
