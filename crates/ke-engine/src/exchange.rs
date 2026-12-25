//! What the threads of the game and of the screens hand to each other.
//!
//! Neither waits for the other. A lock is held for as long as it takes to move a few pointers.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use ke_frame::{Command, InterfaceView, ProgramCommand, ProgramView};
use ke_math::Vec2;
use ke_ui::Sound;

use crate::front::Front;
use crate::open_game::OpenGame;
use crate::speakers::Speakers;

/// Everything that can be seen and heard after a step.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    pub program: Arc<ProgramView>,
    /// The game whose files are open.
    pub game: Option<Arc<OpenGame>>,
    pub speakers: Option<Arc<Speakers>>,
    pub play: Arc<InterfaceView>,
}

/// What the player and the screens want since the last step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wishes {
    /// Where the player steers now, seen from the camera, and which way that looks: see [`StepInput`](ke_frame::StepInput).
    pub movement: Vec2,
    pub heading: f32,
    pub commands: Vec<Command>,
    pub program: Vec<ProgramCommand>,
    /// Sounds of the screens.
    pub sounds: Vec<Sound>,
    /// The player works with another window.
    pub is_away: bool,
    /// Nothing was missing in the last picture.
    pub is_picture_complete: bool,
}

/// Something that a tool wants to know of the screens, or wants to do with them.
type Question = Box<dyn FnOnce(&mut Front) + Send>;

#[derive(Default)]
pub struct Exchange {
    /// The last moment but one, and the last.
    moments: Mutex<Option<[Moment; 2]>>,
    wishes: Mutex<Wishes>,
    questions: Mutex<Vec<Question>>,
    is_over: AtomicBool,
}

impl Wishes {
    /// Adds what came later.
    pub fn add(&mut self, later: Self) {
        let mut all = later;
        all.commands.splice(0..0, self.commands.drain(..));
        all.program.splice(0..0, self.program.drain(..));
        all.sounds.splice(0..0, self.sounds.drain(..));
        *self = all;
    }

    /// Takes everything out but what the player still holds down.
    pub fn take(&mut self) -> Self {
        let (commands, program) = (std::mem::take(&mut self.commands), std::mem::take(&mut self.program));
        Self { commands, program, sounds: std::mem::take(&mut self.sounds), ..self.clone() }
    }
}

impl Exchange {
    /// Hands out what a step has made.
    pub fn publish(&self, moment: Moment) {
        let mut moments = lock(&self.moments);
        let before = moments.take().map_or_else(|| moment.clone(), |[_, last]| last);
        *moments = Some([before, moment]);
    }

    /// The last two moments. `None` before the first step.
    pub fn moments(&self) -> Option<[Moment; 2]> {
        lock(&self.moments).clone()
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
        std::mem::take(&mut *lock(&self.questions))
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
