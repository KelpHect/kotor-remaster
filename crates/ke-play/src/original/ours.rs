use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ke_formats::{ResRef, ResType};
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::area::Destination;
use ke_game::module::Stage;
use ke_game::{Clock, Content, Happening, Output, Streams, Time, World, step};

use super::run::{Call, Run, RunKind};
use super::{OriginalRecording, Recorded, name};
use crate::files::{Library, PlayError, make_step, open_module};
use crate::start::Folders;

/// What our engine did in a module.
#[derive(Default)]
pub(super) struct Ours {
    /// The runs of every script.
    runs: BTreeMap<ResRef, Vec<Run>>,
    /// The scripts of the module by the length of their code.
    names: BTreeMap<usize, BTreeSet<ResRef>>,
    /// The tags of the objects.
    pub tags: BTreeMap<ObjectId, String>,
    /// What isn't over yet, the last one last.
    open: Vec<(ResRef, Run)>,
}

/// What to do after a step that began at this time: nothing but ending a movie, for which time stands still. The recordings
/// never wait for one.
fn answer(began: Time, world: &World) -> StepInput {
    let commands = if world.clock.now() == began { vec![Command::SkipMovie] } else { Vec::new() };
    StepInput { commands, ..StepInput::default() }
}

impl Ours {
    /// Lets our engine do what the original did in a recording. Another seed gives other random numbers.
    pub fn play(
        recording: &OriginalRecording,
        library: &mut impl Library,
        saves: &Path,
        seed: u32,
    ) -> Result<Self, PlayError> {
        let steps = |milliseconds: u32| u64::from(milliseconds) * Clock::STEPS_PER_SECOND / 1000;
        let last = recording.last();
        let mut output = Output::recording();
        let mut world = recording.start(saves).world(library, Folders { saves, ..Folders::default() }, seed)?;
        if seed > 1 {
            world.random = Streams::new(seed);
        }
        let stretches = recording.stretches.iter().map(|stretch| (stretch.module, stretch.start));
        let ends = recording.stretches.iter().skip(1).map(|stretch| stretch.start);
        let on_the_way = stretches.zip(ends).map(|((module, start), end)| (module, end - start));
        let mut input = StepInput::default();
        for (module, stay) in recording.before.iter().copied().chain(on_the_way).chain([(last.module, 0)]) {
            if world.module.name != module {
                open_module(&mut world, library, &Destination::entry(module))?;
                if recording.is_absent {
                    // The party arrives as long as the module is opening, and never later.
                    world.module.stage = Stage::Open;
                }
            }
            for _ in 0..steps(stay) {
                let now = world.clock.now();
                step(&mut world, library.module(module)?, &input, &mut output);
                input = answer(now, &world);
                // The program that recorded has led the player, not the scripts.
                world.destination = None;
            }
        }
        let mut ours = Self::default();
        let content = library.module(last.module)?;
        for id in content.ids().filter(|id| id.kind == ResType::NCS) {
            if let Some(program) = content.script(id.name) {
                ours.names.entry(program.code().len()).or_default().insert(id.name);
            }
        }
        // The original spreads the first turns over many frames, so ours gets a little more time.
        for step in 0..steps(last.end - last.start + 2000) {
            let now = world.clock.now();
            make_step(&mut world, library, &input, &mut output)?;
            input = answer(now, &world);
            if world.module.name != last.module {
                break;
            }
            ours.note(&world, library.module(last.module)?, &output, (step * 1000 / Clock::STEPS_PER_SECOND) as u32);
        }
        Ok(ours)
    }

    /// Takes in what happened in a step.
    fn note(&mut self, world: &World, content: &Content, output: &Output, time: u32) {
        for happening in output.happenings() {
            match happening {
                Happening::Script { script, object } => {
                    self.open.push((*script, Run::new(RunKind::Script, Some(*object), time)));
                }
                Happening::Piece { script, object } => {
                    self.open.push((*script, Run::new(RunKind::Piece, Some(*object), time)));
                }
                Happening::Action(_) => {}
                Happening::Answer { action, position, arguments, answer } => {
                    if let Some((_, run)) = self.open.last_mut() {
                        run.calls.push(Call::of_ours(content.game(), *action, *position, arguments, answer.as_ref()));
                    }
                }
                Happening::End => {
                    if let Some((script, run)) = self.open.pop() {
                        self.runs.entry(script).or_default().push(run);
                    }
                }
            }
        }
        for id in world.objects.placed() {
            if let Some(object) = world.objects.get(*id) {
                self.tags.entry(*id).or_insert_with(|| object.tag().to_string());
            }
        }
    }

    /// Adds what our engine did with another seed.
    pub fn add(&mut self, other: Self) {
        for (script, runs) in other.runs {
            self.runs.entry(script).or_default().extend(runs);
        }
        self.tags.extend(other.tags);
    }

    /// The name of the script that a recorded run belongs to, and our runs of it. Several names when many scripts fit and
    /// none of them ran in our engine.
    pub fn runs_of(&self, recorded: &Recorded, content: &Content) -> (String, Vec<&Run>) {
        let names: Vec<ResRef> = match recorded.length {
            Some(length) => self.names.get(&length).into_iter().flatten().copied().collect(),
            None => self.names.values().flatten().copied().collect(),
        };
        let fits = |script: &ResRef| content.script(*script).is_some_and(|program| recorded.run.fits(program));
        let names: Vec<ResRef> = names.into_iter().filter(fits).collect();
        let ran =
            |script: &ResRef| self.runs.get(script).into_iter().flatten().any(|run| run.kind == recorded.run.kind);
        let ran: Vec<ResRef> = names.iter().copied().filter(ran).collect();
        let runs = ran.iter().filter_map(|script| self.runs.get(script)).flatten();
        let runs = runs.filter(|run| run.kind == recorded.run.kind).collect();
        let shown = if ran.is_empty() { names } else { ran };
        let shown = match (&shown[..], recorded.length) {
            ([], Some(length)) => format!("a script of {length} bytes"),
            ([], None) => "a script".to_owned(),
            (names, _) => names.iter().map(ResRef::as_str).collect::<Vec<_>>().join(" or "),
        };
        (name(&shown, recorded.run.kind), runs)
    }
}
