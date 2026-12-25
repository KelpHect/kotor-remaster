use std::any::Any;
use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use ke_formats::ResRef;
use ke_frame::StepInput;
use ke_game::{Clock, Output, World};
use ke_reflect::Reflect;
use ke_reflect::binary::to_bytes;

use crate::files::{Files, PlayError, make_step};
use crate::start::Start;
use crate::troubles::{Trouble, Troubles};

/// What a look at a module found: the player arrives, and some time passes.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Visit {
    /// The module.
    pub module: ResRef,
    /// Why it could not be opened, or went no further.
    pub error: Option<String>,
    /// How many objects are in the area at the end.
    pub objects: u32,
    /// How many steps were made.
    pub steps: u32,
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
    /// Opens a module in a new campaign and lets some seconds of the game pass.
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
        let steps = seconds * Clock::STEPS_PER_SECOND as u32;
        let mut times = self.play_once(files, steps)?;
        self.longest_first = longest(&times);
        // The same steps once more say how long they take by themselves: Windows and other programs disturb each time
        // another one. They also have to lead to the same world.
        for _ in 0..2 {
            let mut other = Self { module: self.module, ..Self::default() };
            let again = other.play_once(files, steps)?;
            if other.hash != self.hash {
                self.error = Some("the same campaign goes another way the second time".to_owned());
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
    fn play_once(&mut self, files: &mut Files, steps: u32) -> Result<Vec<f32>, PlayError> {
        let started = Instant::now();
        let mut world = Start::Campaign(self.module).world(files, 1)?;
        self.loading = milliseconds(started);
        let (mut output, mut troubles) = (Output::default(), Troubles::default());
        let mut times = Vec::with_capacity(steps as usize);
        for step in 1..=steps {
            let started = Instant::now();
            let result = make_step(&mut world, files, &StepInput::default(), &mut output);
            times.push(milliseconds(started));
            troubles.collect(files.game(), &world, &output);
            result?;
            self.steps = step;
            if step == steps / 3 {
                self.early_size = size(&world);
            }
        }
        self.troubles = troubles.list();
        self.late_size = size(&world);
        self.objects = world.objects.placed().len() as u32;
        self.hash = format!("{:016x}", world.hash());
        Ok(times)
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

/// Visits modules on several threads. Each has the game to itself, so the results are those of single visits.
pub fn visit_all(files: &Files, modules: &[ResRef], seconds: u32) -> Vec<Visit> {
    let next = AtomicUsize::new(0);
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get).div_ceil(4);
    let work = || {
        let mut files = files.clone();
        let mut visits = Vec::new();
        while let Some(module) = modules.get(next.fetch_add(1, Ordering::Relaxed)) {
            visits.push(Visit::make(&mut files, *module, seconds));
        }
        visits
    };
    let mut visits: Vec<Visit> = thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("a visit has no reason to panic")).collect()
    });
    visits.sort_by_key(|visit| modules.iter().position(|module| *module == visit.module));
    visits
}
