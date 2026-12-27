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
mod walls;

use std::sync::Arc;
use std::time::Instant;

use ke_assets::{Handle, Texture};
use ke_audio::Setting;
use ke_formats::{ResRef, TwoDa};
use ke_frame::{
    Activity, Command, DrawList, GraphicsSettings, InterfaceView, KeySetting, Listener, MovieView, ObjectId,
    ProgramCommand, ProgramView, Settings,
};
use ke_jobs::Background;
use ke_math::{Vec2, Vec3};
use ke_movie::Picture;
use ke_platform::{Event, MouseButton, Pad};
use ke_reflect::CommandError;
use ke_render::{Renderer, Shot};
use ke_ui::creation::ClassSelection;
use ke_ui::play::Playing;
use ke_ui::{Interface, NoSight, Node, Role, Screen, Sight, View, front};

use crate::cursors::Look;
use crate::exchange::{Moment, Moments, Wishes};
use crate::open_game::OpenGame;
use crate::pace::Pace;
use bodies::Bodies;
use camera::{Followed, FreeCamera};
use choice::Choice;
use controls::Controls;
use sight::Scene;
use source::{GameSource, Pictures};
use steering::{Keys, Riding, Steering};
use theater::Theater;
use walls::Rooms;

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
    /// What the pointer looks like.
    look: Look,
    /// What the screens want drawn.
    list: DrawList,
    /// Where they want the pointer.
    pointer: Option<Vec2>,
    /// What tools do in the place of the player.
    made_up: Vec<Event>,
    /// The controller of a tool or a test, in the place of one that is connected.
    made_up_pad: Option<Option<Pad>>,
    shaking: [f32; 2],
    /// How the player wants the picture.
    graphics: GraphicsSettings,
}

struct Open {
    game: Arc<OpenGame>,
    interface: Interface,
    pictures: Pictures,
    bodies: Bodies,
    rooms: Rooms,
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
    /// Whoever has drawn the last picture, if somebody has.
    pub renderer: Option<&'a Renderer>,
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
    /// How strong the left and the right motor of the controller shake it, from 0 to 1.
    pub shaking: [f32; 2],
    /// What the pointer looks like.
    pub look: Look,
    /// How the player wants the picture.
    pub graphics: &'a GraphicsSettings,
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
            look: Look::default(),
            list: DrawList::default(),
            pointer: None,
            made_up: Vec::new(),
            made_up_pad: None,
            shaking: [0.0; 2],
            graphics: GraphicsSettings::default(),
        }
    }

    /// Shows a moment and lets the player act on it.
    pub fn frame(&mut self, glance: &Glance) -> Wishes {
        let Moments { now: moment, notices, .. } = glance.moments;
        let view = &*moment.program;
        self.graphics.clone_from(&view.settings.graphics);
        let made_up = std::mem::take(&mut self.made_up);
        let events: Vec<Event> = glance.events.iter().copied().chain(made_up).collect();
        // The left stick is a cross for screens only.
        let top = self.open.as_ref().and_then(|open| open.interface.top_layout());
        self.controls.steers = view.activity == Activity::Playing && top == Some(Playing::default().look().layout);
        let pad = self.made_up_pad.unwrap_or(glance.pad);
        let deeds = self.controls.take_in(&events, pad, &view.settings, glance.seconds);
        let mut wishes = Wishes { is_away: self.controls.is_away(), ..Wishes::default() };
        if let Some(covers) = deeds.covers_display.filter(|covers| *covers != view.settings.graphics.full_screen) {
            let mut settings = view.settings.clone();
            settings.graphics.full_screen = covers;
            wishes.program.push(ProgramCommand::ChangeSettings(Box::new(settings)));
        }
        self.list.items.clear();
        (self.pointer, self.scene, self.shaking) = (None, None, [0.0; 2]);
        self.look = Look { is_pressed: self.controls.is_pressed(), ..Look::default() };
        let Some(open) = Open::of(&mut self.open, moment, &self.workers) else { return wishes };
        // The pictures of the next screen load while a movie is on.
        open.follow(view);
        if let Some((movie, by)) = movie(moment) {
            let seconds = if self.controls.is_away() { 0.0 } else { glance.seconds };
            let is_over = self.theater.play(&movie, &open.game, moment.speakers.as_deref(), seconds, deeds.skips);
            match by {
                Director::Program if is_over => {
                    wishes.program.push(ProgramCommand::EndMovie { number: movie.number });
                }
                // The game knows by itself when it is over.
                Director::Game { can_skip: true } if deeds.skips => wishes.commands.push(Command::SkipMovie),
                _ => {}
            }
            return wishes;
        }
        self.theater.close();
        self.scene = Scene::new(glance.moments, glance.now);
        if let Some(scene) = &mut self.scene {
            let (settings, game) = (&view.settings, open.game.game());
            let keys = open.keys(settings);
            let steering = match &moment.play.minigame {
                Some(_) => {
                    let riding = keys.map(|keys| Riding::read(&self.controls, keys, settings, game));
                    self.look.is_looking = riding.is_some() && !moment.play.paused;
                    let riding = riding.unwrap_or_default();
                    (wishes.steering, wishes.mouse) = (riding.steering, riding.mouse);
                    wishes.commands.extend(riding.buttons.into_iter().map(Command::Minigame));
                    Steering::default()
                }
                None => {
                    let controls = &self.controls;
                    let steering = keys.map(|keys| match moment.play.playing.is_free_look {
                        true => Steering::with_own_eyes(controls, keys, settings, game),
                        false => Steering::read(controls, keys, settings, glance.size[0], game),
                    });
                    let steering = steering.unwrap_or_default();
                    self.look.is_looking = steering.is_looking;
                    steering
                }
            };
            let listener = open.follow_leader(scene, &mut self.camera, &steering, glance, &moment.play);
            if let Some(speakers) = &moment.speakers {
                speakers.audio.set(Setting::Listener(listener));
            }
            (wishes.movement, wishes.heading) = (steering.movement, self.camera.heading());
        }
        let seen = self.scene.as_ref().map(|scene| sight::View {
            scene,
            renderer: glance.renderer,
            bodies: &open.bodies,
            assets: &open.game.assets,
            leader: moment.play.party.first().map_or(ObjectId::INVALID, |leader| leader.object),
            size: glance.size,
        });
        let sight = seen.as_ref().map_or(&NoSight as &dyn Sight, |seen| seen);
        let shown = View { notices, sight, ..View::new(view, &moment.play) };
        let (list, output) = open.interface.frame(shown, &deeds.inputs, glance.seconds, glance.size);
        self.list = list;
        wishes.commands.extend(output.commands);
        wishes.program.extend(output.program);
        (wishes.sounds, wishes.hum, wishes.track) = (output.sounds, output.hum, output.track);
        wishes.is_covered = open.interface.covers_world();
        if open.interface.uses_controller() && !self.controls.is_away() {
            // Whoever plays with keys and mouse has the controller lying somewhere.
            self.shaking = moment.play.rumble;
        }
        (self.pointer, self.look.cursor) = (output.pointer, output.cursor);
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
            shaking: self.shaking,
            look: self.look,
            graphics: &self.graphics,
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

    /// Lets a controller be connected that says this, or none, whatever is there. It stays until another one comes.
    pub fn make_up_pad(&mut self, pad: Option<Pad>) {
        self.made_up_pad = Some(pad);
    }

    /// Lets something happen with the next picture, as if the player had done it.
    pub fn make_up(&mut self, event: Event) {
        self.made_up.push(event);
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
                    rooms: Rooms::new(workers),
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
                Activity::Creating => self.interface.open(ClassSelection::default()),
                Activity::Playing => self.interface.open(Playing::default()),
            }
        }
        match (self.is_loading, view.loading.is_some()) {
            (false, true) => {
                // The menu from which another game was loaded doesn't stay open over that.
                self.interface.close_all_but(Playing::default().look().layout);
                self.interface.open(front::Loading);
            }
            (true, false) => {
                self.interface.close_all();
                if view.activity == Activity::Playing {
                    // It may be another game, of which the display knows nothing yet.
                    self.interface.open(Playing::default());
                }
            }
            _ => {}
        }
        self.is_loading = view.loading.is_some();
    }

    /// The keys for walking and riding, as long as no other screen has them.
    fn keys(&mut self, settings: &Settings) -> Option<&Keys> {
        if self.interface.top_layout() != Some(Playing::default().look().layout) {
            return None;
        }
        if self.keys.as_ref().is_none_or(|(changes, _)| *changes != settings.keys) {
            let table = ResRef::new("keymap").and_then(|name| TwoDa::read(self.game.interface.table(name)?).ok());
            let keys = table.map(|table| Keys::new(&table, settings)).unwrap_or_default();
            self.keys = Some((settings.keys.clone(), keys));
        }
        self.keys.as_ref().map(|(_, keys)| keys)
    }

    /// Puts the camera behind the leader, and says where the player hears from.
    fn follow_leader(
        &mut self,
        scene: &mut Scene,
        camera: &mut FreeCamera,
        steering: &Steering,
        glance: &Glance,
        play: &InterfaceView,
    ) -> Listener {
        /// The height of the head of a man, until the model is loaded.
        const USUAL_HEAD: f32 = 1.68;
        /// And that of the eyes of whoever has no node for them.
        const EYES: f32 = 2.0;
        let follow = scene.after.snapshot.follow;
        let leader = follow.and_then(|follow| scene.instance(follow.object));
        let node = |name| leader.and_then(|leader| self.bodies.node(&self.game.assets, leader.model, name));
        let head = node("camerahook");
        // K1 0x00639d00.
        let eyes = play.playing.is_free_look.then(|| node("freelookhook").or(head).unwrap_or(Vec3::Z * EYES));
        let higher = follow.map_or(0.0, |follow| follow.height);
        let (area, content) = (scene.after.snapshot.area.layout, &scene.after.content);
        let (place, head) = (scene.focus(), head.map_or(USUAL_HEAD, |head| head.z) + higher);
        let walls = self.rooms.of(area, content, &self.game.assets);
        let crowd = &scene.crowd();
        let followed = Followed {
            area,
            content,
            walls,
            renderer: glance.renderer,
            leader,
            place,
            crowd,
            head,
            eyes,
            effects: &scene.after.snapshot.effects,
            step: scene.step(),
            is_paused: play.paused,
        };
        let own = camera.follow(&followed, steering, glance.seconds);
        // It hears from between the camera and the head of the leader, nearer to that (K1 0x005f5370). A camera of the game
        // hears for itself.
        let (seen, share) = scene.after.snapshot.camera.map_or((own, 0.75), |camera| (camera, 0.0));
        scene.camera = own;
        let head = place + Vec3::Z * head;
        Listener { place: seen.eye.lerp(head, share), forward: seen.forward, up: seen.up }
    }
}

/// Who shows a movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Director {
    Program,
    Game { can_skip: bool },
}

/// The movie that is on now: one of the program, or one of the running game.
fn movie(moment: &Moment) -> Option<(MovieView, Director)> {
    if let Some(movie) = &moment.program.movie {
        return Some((movie.clone(), Director::Program));
    }
    let movie = moment.play.movie.as_ref().filter(|_| moment.program.loading.is_none())?;
    // The program counts its movies from 1 on, and will never have that many.
    let view = MovieView { name: movie.name.to_string(), number: !(movie.since as u32) };
    Some((view, Director::Game { can_skip: movie.can_skip }))
}

impl std::fmt::Debug for Screens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screens").field("open", &self.open_layouts()).finish_non_exhaustive()
    }
}
