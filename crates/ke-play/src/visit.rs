use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

use ke_formats::ResRef;
use ke_frame::StepInput;
use ke_game::{Clock, Output, World};
use ke_reflect::Reflect;
use ke_reflect::binary::to_bytes;

use crate::files::{Files, Library, PlayError, make_step};
use crate::player::{Sight, Tour};
use crate::recording::Reload;
use crate::start::Start;
use crate::together;
use crate::troubles::{Trouble, Troubles};

/// What a visit of a module found: the player arrives and walks to every point of the area's paths, as far as the time
/// allows.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Visit {
    /// The module.
    pub module: ResRef,
    /// Why it could not be opened, or went no further.
    pub error: Option<String>,
    /// The module where a script or a door led the party. The visit ends there.
    pub led_to: Option<ResRef>,
    /// How many objects are in the area at the end.
    pub objects: u32,
    /// How many steps were made.
    pub steps: u32,
    /// How many points the paths of the area have.
    pub points: u32,
    /// How many of them the player came to.
    pub reached: u32,
    /// Where the player didn't get to, and why. The first ten.
    pub missed: Vec<String>,
    /// How long it took to read the files and to open the module.
    #[reflect(unit = "ms")]
    pub loading: f32,
    /// How long a step took in the mean.
    #[reflect(unit = "ms")]
    pub mean: f32,
    /// How long the longest step takes when everything it needs was needed before.
    #[reflect(unit = "ms")]
    pub longest: f32,
    /// How many steps take longer than a millisecond then.
    pub slow: u32,
    /// How long the longest step took the first time, when files are decoded that nothing needed before.
    #[reflect(unit = "ms")]
    pub longest_first: f32,
    /// How many bytes the world takes after a third of the time.
    pub early_size: u32,
    /// How many it takes at the end. It shouldn't be much more.
    pub late_size: u32,
    /// What went wrong in scripts and files, the most frequent first.
    pub troubles: Vec<Trouble>,
    /// Stands for the whole state at the end.
    pub hash: String,
}

impl Visit {
    /// Opens a module in a new campaign and lets the player walk around for some seconds of the game.
    pub fn make(files: &mut Files, module: ResRef, seconds: u32) -> Self {
        let mut visit = Self { module, ..Self::default() };
        // A fault of one module shall not hide what the others have to tell.
        visit.error = match panic::catch_unwind(AssertUnwindSafe(|| visit.play(files, seconds))) {
            Ok(Ok(())) => visit.error,
            Ok(Err(error)) => Some(error.to_string()),
            Err(cause) => Some(format!("panic after {} steps: {}", visit.steps, message(&*cause))),
        };
        visit
    }

    fn play(&mut self, files: &mut Files, seconds: u32) -> Result<(), PlayError> {
        let mut inputs = Inputs { tour: Some(Tour::default()), list: Vec::new() };
        let steps = seconds * Clock::STEPS_PER_SECOND as u32;
        let mut times = self.play_once(files, steps, &mut inputs, Reload::Never)?;
        self.longest_first = longest(&times);
        if let Some(tour) = inputs.tour.take() {
            (self.points, self.reached, self.missed) = (tour.points, tour.reached, tour.missed);
            self.missed.truncate(10);
        }
        // The same steps once more say how long they take by themselves: Windows and other programs disturb each time
        // another one. They also have to lead to the same world, with saving and loading on the way or without.
        for (reload, problem) in [
            (Reload::Never, "the same campaign goes another way the second time"),
            (Reload::Every(777), "the campaign goes another way when it is saved and loaded"),
        ] {
            let mut other = Self { module: self.module, ..Self::default() };
            let again = other.play_once(files, self.steps, &mut inputs, reload)?;
            if other.hash != self.hash {
                self.error = Some(problem.to_owned());
                return Ok(());
            }
            times.iter_mut().zip(again).for_each(|(time, again)| *time = time.min(again));
        }
        self.mean = times.iter().sum::<f32>() / times.len() as f32;
        self.longest = longest(&times);
        self.slow = times.iter().filter(|time| **time > 1.0).count() as u32;
        Ok(())
    }

    /// Gives back how long each step took, in milliseconds.
    fn play_once(
        &mut self,
        files: &mut Files,
        steps: u32,
        inputs: &mut Inputs,
        reload: Reload,
    ) -> Result<Vec<f32>, PlayError> {
        let started = Instant::now();
        let mut world = Start::Campaign(self.module).world(files, Path::new(""), 1)?;
        self.loading = milliseconds(started);
        let (mut output, mut troubles) = (Output::default(), Troubles::default());
        let mut times = Vec::with_capacity(steps as usize);
        for step in 1..=steps {
            let input =
                inputs.of_step(step, Sight { world: &world, content: files.module(self.module)?, output: &output });
            let started = Instant::now();
            let result = make_step(&mut world, files, &input, &mut output);
            let time = milliseconds(started);
            troubles.collect(files.game(), &world, &output);
            result?;
            self.steps = step;
            let has_left = world.module.name != self.module;
            // The last step also loads the next module.
            times.push(if has_left { 0.0 } else { time });
            if has_left {
                self.led_to = Some(world.module.name);
                break;
            }
            if step == steps / 3 {
                self.early_size = size(&world);
            }
            if reload.is_due(step) {
                world = World::restore(&world.store()).expect("a world that was just stored is whole");
            }
        }
        self.troubles = troubles.list();
        self.late_size = size(&world);
        self.objects = world.objects.placed().len() as u32;
        self.hash = format!("{:016x}", world.hash());
        Ok(times)
    }
}

/// What the player did in the first visit, to do the same in the others.
struct Inputs {
    tour: Option<Tour>,
    list: Vec<StepInput>,
}

impl Inputs {
    fn of_step(&mut self, step: u32, sight: Sight<'_>) -> StepInput {
        if let Some(tour) = &mut self.tour {
            self.list.push(tour.act(sight));
        }
        self.list.get(step as usize - 1).cloned().unwrap_or_default()
    }
}

fn longest(times: &[f32]) -> f32 {
    times.iter().copied().fold(0.0, f32::max)
}

/// What a panic said.
fn message(cause: &(dyn Any + Send)) -> &str {
    let text = cause.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| cause.downcast_ref::<&str>().copied()).unwrap_or("it said nothing")
}

fn milliseconds(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.0
}

fn size(world: &World) -> u32 {
    to_bytes(world).len() as u32
}

/// Visits modules, several at once. Each visit has the game to itself, so it finds the same as alone.
pub fn visit_all(files: &Files, modules: &[ResRef], seconds: u32) -> Vec<Visit> {
    together::for_each(files, modules, |files, module| Visit::make(files, *module, seconds))
}
