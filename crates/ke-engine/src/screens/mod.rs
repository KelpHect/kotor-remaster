//! What the player sees and touches: screens, movies and the way from keys, mouse and controller to the game.
//!
//! It runs once for every picture, on the render thread, or in step with the game when there is no window. It knows nothing
//! of a graphics card: [`Screens::seen`] says what is to be drawn.

mod bodies;
mod camera;
mod choice;
mod controls;
mod sight;
mod source;
mod steering;
mod theater;

use std::sync::Arc;
use std::time::Instant;

use ke_assets::{Handle, Texture};
use ke_formats::{ResRef, TwoDa};
use ke_frame::{Activity, DrawList, KeySetting, ProgramCommand, ProgramView};
use ke_jobs::Background;
use ke_math::Vec2;
use ke_movie::Picture;
use ke_platform::{Event, Key, MouseButton, Pad};
use ke_reflect::CommandError;
use ke_render::Shot;
use ke_ui::play::Playing;
use ke_ui::{Interface, NoSight, Node, Role, Screen, Sight, View, front};

use crate::exchange::{Moment, Moments, Wishes};
use crate::host::STEP;
use crate::open_game::OpenGame;
use crate::pace::Pace;
use bodies::Bodies;
use camera::{Followed, FreeCamera};
use choice::Choice;
use controls::Controls;
use sight::Scene;
use source::{GameSource, Pictures};
use steering::{Keys, Steering};
use theater::Theater;

/// The screens of the open game, and what the player does with them.
pub struct Screens {
    /// The game whose screens are open. Without one there is nothing to show.
    open: Option<Open>,
    workers: Background,
    controls: Controls,
    theater: Theater,
    camera: FreeCamera,
    /// The world, while there is one.
    scene: Option<Scene>,
    /// The mouse turns the camera.
    is_looking: bool,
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
    bodies: Bodies,
    /// The keys for walking, and the changes of the player that they were made with.
    keys: Option<(Vec<KeySetting>, Keys)>,
    activity: Activity,
    is_loading: bool,
}

/// What happened since the last picture.
#[derive(Clone, Copy, Debug)]
pub struct Glance<'a> {
    pub events: &'a [Event],
    pub pad: Option<Pad>,
    /// When the picture is made. Without a clock it shows the last step.
    pub now: Option<Instant>,
    /// How long ago the last picture was, in seconds.
    pub seconds: f32,
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
    pub moments: &'a Moments,
}

/// What is to be drawn: the movie, or else the screens over the world.
#[derive(Debug)]
pub struct Seen<'a> {
    pub game: Option<&'a Arc<OpenGame>>,
    pub movie: Option<&'a Picture>,
    pub world: Option<Shot<'a>>,
    pub list: &'a DrawList,
    /// The textures for the numbers in the list.
    pub pictures: Vec<Handle<Texture>>,
    /// The pixel of the display to which the pointer has to go.
    pub pointer: Option<Vec2>,
    /// The pointer stays where it is, because the mouse turns the camera.
    pub is_looking: bool,
}

impl Screens {
    pub fn new(pace: Pace, workers: Background) -> Self {
        Self {
            open: None,
            controls: Controls::default(),
            theater: Theater::new(pace, workers.clone()),
            workers,
            camera: FreeCamera::default(),
            scene: None,
            is_looking: false,
            list: DrawList::default(),
            pointer: None,
            made_up: Vec::new(),
        }
    }

    /// Shows a moment and lets the player act on it.
    pub fn frame(&mut self, glance: &Glance) -> Wishes {
        let Moments { now: moment, notices, .. } = glance.moments;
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
        (self.pointer, self.scene, self.is_looking) = (None, None, false);
        let Some(open) = Open::of(&mut self.open, moment, &self.workers) else { return wishes };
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
        self.scene = Scene::new(glance.moments, fraction(glance));
        if let Some(scene) = &mut self.scene {
            let steering = open.steer(&self.controls, view, glance.size[0]);
            open.follow_leader(scene, moment, &mut self.camera, &steering, glance.seconds);
            (wishes.movement, wishes.heading) = (steering.movement, self.camera.heading());
            self.is_looking = steering.is_looking;
        }
        let seen =
            self.scene.as_ref().map(|scene| sight::View { scene, bodies: &open.bodies, assets: &open.game.assets });
        let sight = seen.as_ref().map_or(&NoSight as &dyn Sight, |seen| seen);
        let shown = View { notices, sight, ..View::new(view, &moment.play) };
        let (list, output) = open.interface.frame(shown, &deeds.inputs, glance.seconds, glance.size);
        self.list = list;
        wishes.commands = output.commands;
        wishes.program.extend(output.program);
        wishes.sounds = output.sounds;
        wishes.is_covered = open.interface.covers_world();
        self.pointer = output.pointer;
        wishes
    }

    /// What the last [`frame`](Self::frame) wants drawn.
    pub fn seen(&mut self) -> Seen<'_> {
        Seen {
            game: self.open.as_ref().map(|open| &open.game),
            movie: self.theater.picture(),
            world: self.scene.as_ref().map(Scene::shot),
            list: &self.list,
            pictures: self.open.as_ref().map(|open| open.pictures.handles()).unwrap_or_default(),
            pointer: self.pointer,
            is_looking: self.is_looking,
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

    /// Presses a key with the next picture, or lets go of it.
    pub fn press_key(&mut self, code: u8, is_down: bool) {
        self.made_up.push(if is_down { Event::KeyDown(Key(code)) } else { Event::KeyUp(Key(code)) });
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
    fn of<'a>(this: &'a mut Option<Self>, moment: &Moment, workers: &Background) -> Option<&'a mut Self> {
        let is_same = |game: &Arc<OpenGame>| this.as_ref().is_some_and(|open| Arc::ptr_eq(&open.game, game));
        if !moment.game.as_ref().is_some_and(is_same) {
            *this = moment.game.as_ref().map(|game| {
                let pictures = Pictures::default();
                let interface = Interface::new(GameSource::new(game.clone(), pictures.clone(), workers));
                Self {
                    game: game.clone(),
                    interface,
                    pictures,
                    bodies: Bodies::default(),
                    keys: None,
                    activity: Activity::Starting,
                    is_loading: false,
                }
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
                Activity::Starting => {}
                Activity::Choosing => self.interface.open(Choice),
                Activity::Menu => self.interface.open(front::MainMenu::default()),
                Activity::Playing => self.interface.open(Playing::default()),
            }
        }
        // It closes itself when nothing is loaded any more.
        if view.loading.is_some() && !self.is_loading {
            self.interface.open(front::Loading);
        }
        self.is_loading = view.loading.is_some();
    }

    /// What the player does with the leader and the camera, as long as no other screen has the keys.
    fn steer(&mut self, controls: &Controls, view: &ProgramView, width: u32) -> Steering {
        if self.interface.top_layout() != Some(Playing::default().look().layout) {
            return Steering::default();
        }
        let settings = &view.settings;
        if self.keys.as_ref().is_none_or(|(changes, _)| *changes != settings.keys) {
            let table = ResRef::new("keymap").and_then(|name| TwoDa::read(self.game.interface.table(name)?).ok());
            let keys = table.map(|table| Keys::new(&table, settings)).unwrap_or_default();
            self.keys = Some((settings.keys.clone(), keys));
        }
        let Some((_, keys)) = &self.keys else { return Steering::default() };
        Steering::read(controls, keys, settings, width)
    }

    /// Puts the camera behind the leader.
    fn follow_leader(
        &self,
        scene: &mut Scene,
        moment: &Moment,
        camera: &mut FreeCamera,
        steering: &Steering,
        seconds: f32,
    ) {
        /// The height of the head of a man, until the model is loaded.
        const USUAL_HEAD: f32 = 1.68;
        let leader = moment.play.party.first().and_then(|leader| scene.instance(leader.object));
        let head = leader.and_then(|leader| self.bodies.node(&self.game.assets, leader.model, "camerahook"));
        let followed = Followed {
            area: scene.after.snapshot.area.layout,
            content: &scene.after.content,
            leader,
            place: scene.focus(),
            head: head.map_or(USUAL_HEAD, |head| head.z),
        };
        scene.camera = camera.follow(&followed, steering, seconds);
    }
}

/// How far the picture is on the way from the last step but one to the last. The world is seen a step late, so that there is
/// always a step to go to.
fn fraction(glance: &Glance) -> f32 {
    let Some(now) = glance.now else { return 1.0 };
    (now.saturating_duration_since(glance.moments.now.due).as_secs_f32() / STEP.as_secs_f32()).min(1.0)
}

impl std::fmt::Debug for Screens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screens").field("open", &self.open_layouts()).finish_non_exhaustive()
    }
}
