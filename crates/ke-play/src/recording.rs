use std::collections::BTreeMap;
use std::num::NonZeroU32;

use ke_formats::ResRef;
use ke_frame::StepInput;
use ke_game::{Output, World};
use ke_reflect::binary::{DocumentError, from_document, to_document};
use ke_reflect::{Change, Deadline, Reflect, compare};

use crate::files::{Library, PlayError, make_step};

/// A session that can be played again.
///
/// The result of a step depends only on the world before it and on what comes from outside. So the start and the inputs
/// are enough to repeat everything. The rest is there to notice when a repetition goes another way, and to see what is
/// different then.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Recording {
    /// What came from outside, in its order.
    causes: Vec<Cause>,
    /// How many steps it has.
    steps: u32,
    /// A number for the world after some of the steps: the lower half of its hash.
    hashes: BTreeMap<u32, [u8; 4]>,
    /// The whole world after some of the steps, as [`World::store`] gives it.
    marks: BTreeMap<u32, Vec<u8>>,
}

/// Something from outside that decides how the game goes on.
#[derive(Clone, Debug, PartialEq, Reflect)]
enum Cause {
    /// The world was put in its place: at the start, by loading a save, or because a tool changed something in it.
    World(Vec<u8>),
    /// Steps in which the player held the same controls. The commands came with the first one.
    Steps { input: StepInput, count: u32 },
}

impl Recording {
    /// How many steps it has.
    pub fn steps(&self) -> u32 {
        self.steps
    }

    /// The recording in the form in which files hold it.
    pub fn store(&self) -> Vec<u8> {
        to_document(self)
    }

    /// Reads what [`Self::store`] gives.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged or comes from a newer program.
    pub fn restore(file: &[u8]) -> Result<Self, DocumentError> {
        from_document(file)
    }

    /// Plays it again and compares the world with the recorded one after every step of which the recording has a number.
    ///
    /// Stops when the deadline is over. The answer then has fewer steps than the recording.
    ///
    /// # Errors
    ///
    /// Fails when a module can't be opened, or when a stored world can't be read.
    pub fn play(&self, library: &mut impl Library, reload: Reload, deadline: Deadline) -> Result<Replay, ReplayError> {
        let mut replay = Replay::default();
        let mut world = World::new(1);
        let mut output = Output::default();
        for cause in &self.causes {
            let (input, count) = match cause {
                Cause::World(stored) => {
                    // What comes after it says nothing about what went before.
                    if replay.difference.is_some() {
                        return Ok(replay);
                    }
                    world = World::restore(stored)?;
                    continue;
                }
                Cause::Steps { input, count } => (input, *count),
            };
            let mut input = input.clone();
            for _ in 0..count {
                if deadline.is_over() {
                    return Ok(replay);
                }
                make_step(&mut world, library, &input, &mut output)?;
                input.commands.clear();
                replay.steps += 1;
                self.compare(&world, &mut replay)?;
                if replay.difference.as_ref().is_some_and(|difference| difference.compared.is_some()) {
                    return Ok(replay);
                }
                if reload.is_due(replay.steps) {
                    world = World::restore(&world.store())?;
                }
            }
        }
        Ok(replay)
    }

    fn compare(&self, world: &World, replay: &mut Replay) -> Result<(), ReplayError> {
        let step = replay.steps;
        if replay.difference.is_none()
            && let Some(hash) = self.hashes.get(&step)
        {
            if *hash == short_hash(world) {
                replay.same = step;
            } else {
                let (same, module) = (replay.same, world.module.name);
                replay.difference = Some(Difference { same, step, module, compared: None, changes: Vec::new() });
            }
        }
        if let (Some(difference), Some(mark)) = (&mut replay.difference, self.marks.get(&step)) {
            difference.compared = Some(step);
            difference.changes = compare(&World::restore(mark)?, world);
        }
        Ok(())
    }
}

fn short_hash(world: &World) -> [u8; 4] {
    let [a, b, c, d, ..] = world.hash().to_le_bytes();
    [a, b, c, d]
}

/// Whether a replay saves the game now and then and goes on from the file, which must change nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reload {
    /// It doesn't.
    #[default]
    Never,
    /// It does so after this many steps, again and again.
    Every(u32),
}

impl Reload {
    pub(crate) fn is_due(self, step: u32) -> bool {
        matches!(self, Self::Every(steps) if step.is_multiple_of(steps))
    }
}

/// How a repetition went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replay {
    /// How many steps were made.
    pub steps: u32,
    /// The last step after which the world was seen to be the recorded one.
    pub same: u32,
    /// Where it left the recorded way, if it did.
    pub difference: Option<Difference>,
}

/// Where a repetition left the recorded way.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// The last step before that after which it was, or 0.
    pub same: u32,
    /// The first step, counted from 1, after which the world was seen not to be the recorded one.
    pub step: u32,
    /// The module in that step.
    pub module: ResRef,
    /// The next step after which the whole world was recorded. The changes are those between both worlds after this one.
    pub compared: Option<u32>,
    /// What turns the recorded world into the one of the repetition.
    pub changes: Vec<Change>,
}

/// Why a recording can't be played.
#[derive(Debug)]
pub enum ReplayError {
    /// The game can't go on.
    Play(PlayError),
    /// A stored world can't be read.
    World(DocumentError),
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Play(error) => error.fmt(f),
            Self::World(error) => write!(f, "a recorded world: {error}"),
        }
    }
}

impl std::error::Error for ReplayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Play(error) => Some(error),
            Self::World(error) => Some(error),
        }
    }
}

impl From<PlayError> for ReplayError {
    fn from(error: PlayError) -> Self {
        Self::Play(error)
    }
}

impl From<DocumentError> for ReplayError {
    fn from(error: DocumentError) -> Self {
        Self::World(error)
    }
}

/// Makes a recording while a game is played.
#[derive(Debug)]
pub struct Recorder {
    recording: Recording,
    checks: Checks,
    /// The hash of the world after the last step, if somebody has asked for it.
    last: Option<u64>,
}

/// How often a recording notes the state of the world, by which a repetition finds out that it goes another way. Looking at
/// the whole world of a long campaign takes several times as long as a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checks {
    /// After every so many steps, and the whole world every 30 seconds of the game.
    Every(NonZeroU32),
    /// Only at the end, which leaves the steps as quick as they are.
    AtTheEnd,
}

impl Recorder {
    /// How many steps lie between two worlds that are recorded whole. One of a large area has some 30 kilobytes.
    const MARKS: u32 = 1800;

    /// Begins an empty recording.
    pub fn new(checks: Checks) -> Self {
        Self { recording: Recording::default(), checks, last: None }
    }

    /// Keeps in mind how the world is, because somebody may change it before the next step.
    pub fn remember(&mut self, world: &World) {
        self.last.get_or_insert_with(|| world.hash());
    }

    /// Looks at the world before steps are made. When it isn't as it was at the last [`Self::remember`], somebody has loaded
    /// a game or changed something, and the recording gets the whole world.
    pub fn look(&mut self, world: &World) {
        let is_other = |last: u64| last != world.hash();
        if self.recording.causes.is_empty() || self.last.take().is_some_and(is_other) {
            self.recording.causes.push(Cause::World(world.store()));
        }
    }

    /// Notes a step with what came from outside and the world after it.
    pub fn step(&mut self, input: &StepInput, world: &World) {
        let recording = &mut self.recording;
        match recording.causes.last_mut() {
            Some(Cause::Steps { input: last, count }) if goes_on(last, input) => *count += 1,
            _ => recording.causes.push(Cause::Steps { input: input.clone(), count: 1 }),
        }
        recording.steps += 1;
        self.last = None;
        let Checks::Every(steps) = self.checks else { return };
        if recording.steps.is_multiple_of(steps.get()) {
            recording.hashes.insert(recording.steps, short_hash(world));
        }
        if recording.steps.is_multiple_of(Self::MARKS) {
            recording.marks.insert(recording.steps, world.store());
        }
    }

    /// The recording up to now. `world` is the one after the last step.
    pub fn recording(&self, world: &World) -> Recording {
        let mut recording = self.recording.clone();
        let is_as_it_was = self.last.is_none_or(|last| last == world.hash());
        if is_as_it_was && recording.steps > 0 {
            recording.hashes.insert(recording.steps, short_hash(world));
            recording.marks.entry(recording.steps).or_insert_with(|| world.store());
        }
        recording
    }
}

/// Whether an input only holds on to what the last one had.
fn goes_on(last: &StepInput, input: &StepInput) -> bool {
    input.commands.is_empty()
        && input.movement.to_array().map(f32::to_bits) == last.movement.to_array().map(f32::to_bits)
        && input.heading.to_bits() == last.heading.to_bits()
}
