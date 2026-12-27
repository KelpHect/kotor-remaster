//! What the threads of the game and of the screens hand to each other.
//!
//! Neither waits for the other. A lock is held for as long as it takes to move a few pointers.

use std::fmt;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ke_frame::{Command, InterfaceView, Notice, ProgramCommand, ProgramView, Snapshot};
use ke_game::Content;
use ke_graph::Capture;
use ke_math::Vec2;
use ke_ui::{Hum, Sound, Track};

use crate::front::Front;
use crate::open_game::OpenGame;
use crate::speakers::Speakers;

/// Everything that can be seen and heard after a step of the program.
#[derive(Clone, Debug)]
pub struct Moment {
    /// The number of the step.
    pub number: u64,
    /// When it was due.
    pub due: Instant,
    pub program: Arc<ProgramView>,
    /// The game whose files are open.
    pub game: Option<Arc<OpenGame>>,
    pub speakers: Option<Arc<Speakers>>,
    pub play: Arc<InterfaceView>,
    /// The world, while a game runs.
    pub world: Option<WorldNow>,
    /// What the player is told of this step.
    pub notices: Vec<Notice>,
    /// Somebody wants a picture of the world as it is now, without the screens over it.
    pub photo: Option<SyncSender<Capture>>,
}

/// The world after a step of the game.
#[derive(Clone, Debug)]
pub struct WorldNow {
    /// When the step was due, and how long it takes until the next one. The time of a game can go slower than the clock.
    pub since: Instant,
    pub lasts: Duration,
    pub snapshot: Arc<Snapshot>,
    /// The files of the module in which the party is.
    pub content: Arc<Content>,
}

/// What the screens know of the last steps.
#[derive(Clone, Debug)]
pub struct Moments {
    pub now: Moment,
    /// The world before the last step of the game.
    pub before: Option<Arc<Snapshot>>,
    /// What the player is told of all steps since the last picture.
    pub notices: Vec<Notice>,
    /// Those who want a picture of the world.
    pub photos: Vec<SyncSender<Capture>>,
}

/// What the player and the screens want since the last step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wishes {
    /// Where the player steers now, seen from the camera, and which way that looks: see [`StepInput`](ke_frame::StepInput).
    pub movement: Vec2,
    pub heading: f32,
    /// The same for a race or a turret, and how far the mouse has gone since the last step.
    pub steering: Vec2,
    pub mouse: Vec2,
    pub commands: Vec<Command>,
    pub program: Vec<ProgramCommand>,
    /// Sounds of the screens, and one that is heard all the time.
    pub sounds: Vec<Sound>,
    pub hum: Option<Hum>,
    /// What a screen plays in place of the menu's music.
    pub track: Option<Track>,
    /// The player works with another window.
    pub is_away: bool,
    /// A page of the menu covers the world.
    pub is_covered: bool,
    /// The number of the last step whose picture had nothing missing.
    pub drawn: Option<u64>,
}

/// Something that a tool wants to know of the screens, or wants to do with them.
type Question = Box<dyn FnOnce(&mut Front) + Send>;

#[derive(Default)]
pub struct Exchange {
    moments: Mutex<Option<Moments>>,
    wishes: Mutex<Wishes>,
    questions: Mutex<Vec<Question>>,
    is_over: AtomicBool,
}

impl Moment {
    /// The start of the program, before there is anything to see.
    pub fn first(due: Instant) -> Self {
        Self {
            number: 0,
            due,
            program: Arc::default(),
            game: None,
            speakers: None,
            play: Arc::default(),
            world: None,
            notices: Vec::new(),
            photo: None,
        }
    }
}

impl Moments {
    /// The start of the program.
    pub fn first(due: Instant) -> Self {
        Self { now: Moment::first(due), before: None, notices: Vec::new(), photos: Vec::new() }
    }

    /// Goes on to the next moment.
    pub fn push(&mut self, mut next: Moment) {
        self.notices.append(&mut next.notices);
        self.photos.extend(next.photo.take());
        let before = mem::replace(&mut self.now, next).world;
        // The program goes on without a step of the game while that is slow or waits.
        let is_same = match (&before, &self.now.world) {
            (Some(before), Some(now)) => Arc::ptr_eq(&before.snapshot, &now.snapshot),
            _ => false,
        };
        if !is_same {
            self.before = before.map(|world| world.snapshot);
        }
    }

    /// Takes them out for a picture. What the player is told now isn't told again.
    pub fn take(&mut self) -> Self {
        let (notices, photos) = (mem::take(&mut self.notices), mem::take(&mut self.photos));
        Self { notices, photos, ..self.clone() }
    }
}

impl Wishes {
    /// Adds what came later.
    pub fn add(&mut self, later: Self) {
        let mut all = later;
        // A gun shoots as long as its button is down, so each picture asks for it. Once is enough for a step.
        all.commands.retain(|command| !matches!(command, Command::Minigame(_)) || !self.commands.contains(command));
        all.commands.splice(0..0, self.commands.drain(..));
        all.program.splice(0..0, self.program.drain(..));
        all.sounds.splice(0..0, self.sounds.drain(..));
        all.mouse += self.mouse;
        *self = all;
    }

    /// Takes everything out but what the player still holds down.
    pub fn take(&mut self) -> Self {
        let (commands, program) = (mem::take(&mut self.commands), mem::take(&mut self.program));
        let (sounds, mouse) = (mem::take(&mut self.sounds), mem::take(&mut self.mouse));
        Self { commands, program, sounds, mouse, ..self.clone() }
    }
}

impl Exchange {
    /// Hands out what a step has made.
    pub fn publish(&self, moment: Moment) {
        lock(&self.moments).get_or_insert_with(|| Moments::first(moment.due)).push(moment);
    }

    /// The last two moments. `None` before the first step.
    pub fn moments(&self) -> Option<Moments> {
        lock(&self.moments).as_mut().map(Moments::take)
    }

    pub fn wish(&self, wishes: Wishes) {
        lock(&self.wishes).add(wishes);
    }

    pub fn take_wishes(&self) -> Wishes {
        lock(&self.wishes).take()
    }

    pub fn ask(&self, question: impl FnOnce(&mut Front) + Send + 'static) {
        lock(&self.questions).push(Box::new(question));
    }

    pub fn take_questions(&self) -> Vec<impl FnOnce(&mut Front) + use<>> {
        mem::take(&mut *lock(&self.questions))
    }

    /// Says that one of the threads has ended, so that the other does, too.
    pub fn end(&self) {
        self.is_over.store(true, Ordering::Relaxed);
    }

    pub fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Relaxed)
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().expect("nothing panics while it moves a few pointers")
}

impl fmt::Debug for Exchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exchange").field("is_over", &self.is_over()).finish_non_exhaustive()
    }
}
