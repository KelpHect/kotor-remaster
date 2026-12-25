//! What the player sees and touches: screens, movies and the way from keys, mouse and controller to the game.
//!
//! It runs once for every picture, on the render thread, or in step with the game when there is no window. It knows nothing
//! of a graphics card: [`Screens::seen`] says what is to be drawn.

mod choice;
mod controls;
mod source;
mod theater;

use std::sync::Arc;

use ke_assets::{Handle, Texture};
use ke_frame::{Activity, DrawList, ProgramCommand, ProgramView};
use ke_jobs::Background;
use ke_math::Vec2;
use ke_movie::Picture;
use ke_platform::{Event, Key, MouseButton, Pad};
use ke_reflect::CommandError;
use ke_ui::{Interface, Node, Role, View, front};

use crate::exchange::{Moment, Wishes};
use crate::open_game::OpenGame;
use crate::pace::Pace;
use choice::Choice;
use controls::Controls;
use source::{GameSource, Pictures};
use theater::Theater;

/// The screens of the open game, and what the player does with them.
pub struct Screens {
    /// The game whose screens are open. Without one there is nothing to show.
    open: Option<Open>,
    controls: Controls,
    theater: Theater,
    /// What the screens want drawn.
    list: DrawList,
    /// Where they want the pointer.
    pointer: Option<Vec2>,
    /// What tools do in the place of the player.
    made_up: Vec<Event>,
}

struct Open {
    game: Arc<OpenGame>,
    interface: Interface,
    pictures: Pictures,
    activity: Activity,
    is_loading: bool,
}

/// What happened since the last picture.
#[derive(Clone, Copy, Debug)]
pub struct Glance<'a> {
    pub events: &'a [Event],
    pub pad: Option<Pad>,
    /// How long ago the last picture was, in seconds.
    pub seconds: f32,
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
    /// The last moment but one, and the last.
    pub moments: &'a [Moment; 2],
}

/// What is to be drawn: the movie, or else the screens over the world.
#[derive(Debug)]
pub struct Seen<'a> {
    pub game: Option<&'a Arc<OpenGame>>,
    pub movie: Option<&'a Picture>,
    pub list: &'a DrawList,
    /// The textures for the numbers in the list.
    pub pictures: Vec<Handle<Texture>>,
    /// The pixel of the display to which the pointer has to go.
    pub pointer: Option<Vec2>,
}

impl Screens {
    pub fn new(pace: Pace, workers: Background) -> Self {
        Self {
            open: None,
            controls: Controls::default(),
            theater: Theater::new(pace, workers),
            list: DrawList::default(),
            pointer: None,
            made_up: Vec::new(),
        }
    }

    /// Shows a moment and lets the player act on it.
    pub fn frame(&mut self, glance: &Glance) -> Wishes {
        let [_, moment] = glance.moments;
        let view = &*moment.program;
        let made_up = std::mem::take(&mut self.made_up);
        let events: Vec<Event> = glance.events.iter().copied().chain(made_up).collect();
        let deeds = self.controls.take_in(&events, glance.pad, &view.settings, glance.seconds);
        let mut wishes = Wishes { is_away: self.controls.is_away(), ..Wishes::default() };
        if let Some(covers) = deeds.covers_display.filter(|covers| *covers != view.settings.graphics.full_screen) {
            let mut settings = view.settings.clone();
            settings.graphics.full_screen = covers;
            wishes.program.push(ProgramCommand::ChangeSettings(Box::new(settings)));
        }
        self.list.items.clear();
        self.pointer = None;
        let Some(open) = Open::of(&mut self.open, moment) else { return wishes };
        // The pictures of the next screen load while a movie is on.
        open.follow(view);
        if let Some(movie) = &view.movie {
            let seconds = if self.controls.is_away() { 0.0 } else { glance.seconds };
            if self.theater.play(movie, &open.game, moment.speakers.as_deref(), seconds, deeds.skips) {
                wishes.program.push(ProgramCommand::EndMovie { number: movie.number });
            }
            return wishes;
        }
        self.theater.close();
        let shown = View::new(view, &moment.play);
        let (list, output) = open.interface.frame(shown, &deeds.inputs, glance.seconds, glance.size);
        self.list = list;
        wishes.commands = output.commands;
        wishes.program.extend(output.program);
        wishes.sounds = output.sounds;
        self.pointer = output.pointer;
        wishes
    }

    /// What the last [`frame`](Self::frame) wants drawn.
    pub fn seen(&mut self) -> Seen<'_> {
        Seen {
            game: self.open.as_ref().map(|open| &open.game),
            movie: self.theater.picture(),
            list: &self.list,
            pictures: self.open.as_ref().map(|open| open.pictures.handles()).unwrap_or_default(),
            pointer: self.pointer,
        }
    }

    /// Clicks a control of the topmost screen with the next picture, or a row of a list.
    pub fn press(&mut self, tag: &str, row: Option<u32>) -> Result<(), CommandError> {
        let nodes = self.describe();
        let mut found = nodes.iter().filter(|node| node.tag == tag && (node.role == Role::Row) == row.is_some());
        let node = found.nth(row.unwrap_or(0) as usize).ok_or_else(|| {
            let mut tags: Vec<&str> = nodes.iter().map(|node| node.tag.as_str()).collect();
            tags.dedup();
            format!("there is no {tag} on the topmost screen, but {}", tags.join(", "))
        })?;
        if node.is_disabled {
            return Err(format!("{tag} can't be used now").into());
        }
        let middle = (node.place.min + node.place.max) / 2.0;
        self.made_up.extend([
            Event::PointerMoved([middle.x as i32, middle.y as i32]),
            Event::ButtonDown(MouseButton::Left),
            Event::ButtonUp(MouseButton::Left),
        ]);
        Ok(())
    }

    /// Presses a key with the next picture.
    pub fn press_key(&mut self, code: u8) {
        self.made_up.extend([Event::KeyDown(Key(code)), Event::KeyUp(Key(code))]);
    }

    /// The layouts of the open screens, the lowest first.
    pub fn open_layouts(&self) -> Vec<String> {
        self.open.iter().flat_map(|open| open.interface.open_layouts()).map(str::to_owned).collect()
    }

    /// The screen that the player works with, in words.
    pub fn describe(&self) -> Vec<Node> {
        self.open.as_ref().map(|open| open.interface.describe()).unwrap_or_default()
    }
}

impl Open {
    /// The screens of the game that is open now.
    fn of<'a>(this: &'a mut Option<Self>, moment: &Moment) -> Option<&'a mut Self> {
        let is_same = |game: &Arc<OpenGame>| this.as_ref().is_some_and(|open| Arc::ptr_eq(&open.game, game));
        if !moment.game.as_ref().is_some_and(is_same) {
            *this = moment.game.as_ref().map(|game| {
                let pictures = Pictures::default();
                let interface = Interface::new(GameSource::new(game.clone(), pictures.clone()));
                Self { game: game.clone(), interface, pictures, activity: Activity::Starting, is_loading: false }
            });
        }
        this.as_mut()
    }

    /// Opens the screens for what the program does now.
    fn follow(&mut self, view: &ProgramView) {
        if self.activity != view.activity {
            self.activity = view.activity;
            self.interface.close_all();
            self.is_loading = false;
            match view.activity {
                Activity::Starting | Activity::Playing => {}
                Activity::Choosing => self.interface.open(Choice),
                Activity::Menu => self.interface.open(front::MainMenu::default()),
            }
        }
        // It closes itself when nothing is loaded any more.
        if view.loading.is_some() && !self.is_loading {
            self.interface.open(front::Loading);
        }
        self.is_loading = view.loading.is_some();
    }
}

impl std::fmt::Debug for Screens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screens").field("open", &self.open_layouts()).field("theater", &self.theater).finish()
    }
}
