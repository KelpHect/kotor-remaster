//! Recordings of the original games: which scripts ran, and which actions they called, in their order.
//!
//! `engine/tests/fixtures/retail_traces` holds some of modules of the first game. A program that watched the original wrote
//! them, and `tools/harness/semantic_from_events.py` says what is in them. They name a script only by the length of its code, if
//! at all, but every action by its number and its place in the code.
//!
//! The original gives its objects turns until the time of a frame is over, and creatures think at random moments, so its
//! runs come in another order each time. But what one run of a script calls depends only on what the actions answer it.
//! So each recorded run is compared with the run of the same script in our engine that is most like it. Ours plays a module
//! several times with other random numbers, because a run after a rare number has no like otherwise. That makes it easier to be
//! the same, so what is the same at the first time counts apart.

mod ours;
mod read;
mod run;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_game::area::Destination;
use ke_game::{Content, World};
use ke_reflect::Reflect;
use ke_script::{Action, signatures};

use crate::files::{Library, PlayError, open_module};
use crate::start::{Folders, Start, campaign};
use ours::Ours;
use run::{Call, Cell, Run, RunKind};

/// A recording of the original.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalRecording {
    /// The name of the saved game that the recording began with. Without one it began with a new campaign.
    pub save: Option<String>,
    /// The modules through which the session went before, and how many milliseconds it stayed in each.
    before: Vec<(ResRef, u32)>,
    /// Whether the player came into none of the modules but the first: the session went on before the original had loaded what
    /// the player sees. The area lives all the same.
    is_absent: bool,
    /// The modules in which the player was, one after the other.
    stretches: Vec<Stretch>,
}

/// What happened in one module.
#[derive(Clone, Debug, PartialEq)]
struct Stretch {
    module: ResRef,
    /// Milliseconds since the recording began.
    start: u32,
    end: u32,
    runs: Vec<Recorded>,
}

/// A run of a script in the original.
#[derive(Clone, Debug, PartialEq)]
struct Recorded {
    /// The length of the script's code in bytes, unless the recording doesn't tell it.
    length: Option<usize>,
    run: Run,
}

/// How a module of the original compares with ours.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Comparison {
    /// The module.
    pub module: ResRef,
    /// How many runs of scripts are recorded.
    pub runs: u32,
    /// How many of them called the same actions as a run of ours.
    pub same: u32,
    /// How many of these did so when ours played the module for the first time. The rest needed other random numbers.
    pub at_once: u32,
    /// How many of the others got another random number before they went another way.
    pub by_chance: u32,
    /// How many of the others found a flag that was set before the recording began, in a saved game that isn't there. Nothing
    /// in ours can be like them.
    pub by_save: u32,
    /// The saved game that the recording began with, when it isn't there. Then ours began a new campaign instead, and not every
    /// difference is a fault.
    pub missing_save: Option<String>,
    /// Each script that the original ran.
    pub scripts: Vec<ScriptComparison>,
}

/// How the runs of a script in a recording compare with ours.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct ScriptComparison {
    /// The script, or how long its code is when none of the module's fits. A piece of a script that was put off counts apart
    /// from those that begin at its start.
    pub script: String,
    /// How often it ran in the recording.
    pub recorded: u32,
    /// How often it ran in our engine in the same time, when it played the module for the first time.
    pub ours: u32,
    /// How many of the recorded runs called the same actions as one of ours.
    pub same: u32,
    /// The ways that the other runs went.
    pub differences: Vec<RunDifference>,
}

/// Where runs of a script went another way than in the original.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct RunDifference {
    /// How many recorded runs did so.
    pub runs: u32,
    /// How many actions were the same.
    pub same_actions: u32,
    /// What the original called next.
    pub original: String,
    /// What ours called next.
    pub ours: String,
    /// Whether a random number was another one before. Then chance is the reason.
    pub after_chance: bool,
    /// Whether a flag of an object (K1 0x0053b760) was set in the original before, but not in ours, and only the missing saved
    /// game can have set it: no script does in the whole recording.
    pub after_save: bool,
    /// The last calls that were the same, with their arguments and answers, in the first of these runs of the original.
    pub original_before: Vec<String>,
    /// The same calls in our run that is most like it.
    pub ours_before: Vec<String>,
}

impl OriginalRecording {
    /// How often ours plays a recording for the page and for the test.
    pub const TRIES: u32 = 4;

    /// Reads a recording.
    ///
    /// # Errors
    ///
    /// Fails when a line isn't an event of a recording.
    pub fn read(text: &str) -> Result<Self, String> {
        read::read(text)
    }

    /// Whether any script is in it.
    pub fn has_scripts(&self) -> bool {
        self.last().runs.iter().any(|recorded| !recorded.run.calls.is_empty())
    }

    /// The module that is compared: the last one. When there are others before it, they are the way there.
    fn last(&self) -> &Stretch {
        self.stretches.last().expect("a recording without a module isn't read")
    }

    /// The saved game that it began with, when it isn't in the folder of all saves.
    fn missing_save(&self, saves: &Path) -> Option<&String> {
        self.save.as_ref().filter(|save| !saves.join(save).is_dir())
    }

    /// The state of the game to begin with. A new campaign takes the place of a missing save.
    ///
    /// The time goes as it does once a game was loaded, which whoever recorded has always done: every module begins at
    /// midnight. Only a session that goes on before the original has loaded what the player sees finds the clock running, and
    /// then a module begins at the hour that its file says (K1 0x004c9050, 0x00603136).
    fn start(&self, library: &mut impl Library, saves: &Path, seed: u32) -> Result<World, PlayError> {
        let mut world = if let Some(save) = self.save.as_ref().filter(|_| self.missing_save(saves).is_none()) {
            Start::Save(save.clone()).world(library, Folders { saves, ..Folders::default() }, seed)?
        } else {
            let module = self.last().module;
            let mut world = campaign(library.module(module)?, None, seed);
            world.campaign.has_loaded = !self.is_absent;
            open_module(&mut world, library, &Destination::entry(module))?;
            world
        };
        world.campaign.has_loaded = !self.is_absent;
        Ok(world)
    }

    /// Plays the same module and compares the runs of every script. `saves` is the folder with the saved games that
    /// recordings began with. `calls` is how many calls before a difference to list.
    ///
    /// Ours plays at most `tries` times, each time with other random numbers, until every recorded run has its like: what the
    /// original does after one of its numbers, ours has to do after the same.
    ///
    /// # Errors
    ///
    /// Fails when the module or the saved game can't be opened.
    pub fn compare(
        &self,
        library: &mut impl Library,
        saves: &Path,
        calls: usize,
        tries: u32,
    ) -> Result<Comparison, PlayError> {
        let stretch = self.last();
        let game = library.module(stretch.module)?.game();
        let mut ours = Ours::play(self, library, saves, 1)?;
        let tags = stretch.tags(game);
        let recorded_runs = || stretch.runs.iter().filter(|recorded| !recorded.run.calls.is_empty());
        // How many runs of ours each recorded one can be like, and whether it is like one of them.
        let look = |ours: &Ours, content: &Content| -> Vec<(u32, bool)> {
            let candidates = recorded_runs().map(|recorded| (recorded, ours.runs_of(recorded, content).1));
            candidates.map(|(at, runs)| (runs.len() as u32, runs.iter().any(|run| at.run.likeness(run).1))).collect()
        };
        let first = look(&ours, library.module(stretch.module)?);
        let mut now = first.clone();
        for seed in 2..=tries {
            if now.iter().all(|(_, is_same)| *is_same) {
                break;
            }
            ours.add(Ours::play(self, library, saves, seed)?);
            now = look(&ours, library.module(stretch.module)?);
        }
        let at_once = first.iter().filter(|(_, is_same)| *is_same).count() as u32;
        let mut scripts: BTreeMap<String, ScriptComparison> = BTreeMap::new();
        let (mut runs, mut same, mut by_chance, mut by_save) = (0, 0, 0, 0);
        let missing_save = self.missing_save(saves).cloned();
        let flags_set = stretch.flags_set(game);
        for (recorded, (count, _)) in recorded_runs().zip(first) {
            let (name, candidates) = ours.runs_of(recorded, library.module(stretch.module)?);
            let script = scripts.entry(name.clone()).or_insert_with(|| ScriptComparison {
                script: name,
                recorded: 0,
                ours: count,
                same: 0,
                differences: Vec::new(),
            });
            (runs, script.recorded) = (runs + 1, script.recorded + 1);
            match difference(game, &recorded.run, &candidates, calls, [&tags, &ours.tags], &flags_set) {
                None => (same, script.same) = (same + 1, script.same + 1),
                Some(mut new) => {
                    new.after_save &= missing_save.is_some() && !new.after_chance;
                    by_chance += u32::from(new.after_chance);
                    by_save += u32::from(new.after_save);
                    match script.differences.iter_mut().find(|known| known.is_like(&new)) {
                        Some(known) => known.runs += 1,
                        None => script.differences.push(new),
                    }
                }
            }
        }
        Ok(Comparison {
            module: stretch.module,
            runs,
            same,
            at_once,
            by_chance,
            by_save,
            missing_save,
            scripts: scripts.into_values().collect(),
        })
    }
}

impl Stretch {
    /// The flags that scripts change, whatever they had been.
    fn flags_set(&self, game: Game) -> BTreeSet<(ObjectId, i32)> {
        let calls = self.runs.iter().flat_map(|recorded| &recorded.run.calls);
        calls.filter(|call| action(game, call.action) == Some(Action::SetLocalBoolean)).filter_map(flag).collect()
    }

    /// The tags of objects, as far as scripts have asked for them.
    fn tags(&self, game: Game) -> BTreeMap<ObjectId, String> {
        let mut tags = BTreeMap::new();
        for call in self.runs.iter().flat_map(|recorded| &recorded.run.calls) {
            let (object, tag) = match action(game, call.action) {
                Some(Action::GetTag) => (call.arguments.first(), call.answer.first()),
                Some(Action::GetObjectByTag | Action::GetWaypointByTag) => {
                    (call.answer.first(), call.arguments.first())
                }
                _ => continue,
            };
            if let (Some(Cell::Object(object)), Some(Cell::Text(tag))) = (object, tag) {
                tags.insert(*object, tag.clone());
            }
        }
        tags
    }
}

/// The object and the number of a flag that a script asks for or sets.
fn flag(call: &Call) -> Option<(ObjectId, i32)> {
    match call.arguments[..] {
        [Cell::Object(object), Cell::Int(number), ..] => Some((object, number)),
        _ => None,
    }
}

impl RunDifference {
    /// Whether the same thing went another way.
    fn is_like(&self, other: &Self) -> bool {
        let way = |of: &Self| (of.same_actions, of.after_chance, of.after_save, of.original.clone(), of.ours.clone());
        way(self) == way(other)
    }
}

/// How a recorded run differs from the one of ours that is most like it. Nothing when one is the same.
fn difference(
    game: Game,
    recorded: &Run,
    ours: &[&Run],
    calls: usize,
    [tags, our_tags]: [&BTreeMap<ObjectId, String>; 2],
    flags_set: &BTreeSet<(ObjectId, i32)>,
) -> Option<RunDifference> {
    let closest = ours.iter().max_by_key(|run| recorded.likeness(run));
    let (count, is_same) = closest.map_or((0, false), |run| recorded.likeness(run));
    if is_same {
        return None;
    }
    let next = |run: &Run| run.calls.get(count).map_or_else(|| "it ends".to_owned(), |call| call.name(game));
    let before = |run: &Run, tags| {
        let calls = &run.calls[count.saturating_sub(calls)..count];
        calls.iter().map(|call| call.describe(game, tags)).collect()
    };
    // Another number after the same question leads another way.
    let is_chance = |(original, ours): (&Call, &Call)| original.is_chance(game) && original.answer != ours.answer;
    let is_set = |call: &Call| call.answer.first().is_some_and(|answer| *answer != Cell::Int(0));
    let is_from_save = |(original, ours): (&Call, &Call)| {
        action(game, original.action) == Some(Action::GetLocalBoolean)
            && (is_set(original) && !is_set(ours))
            && flag(original).is_some_and(|flag| !flags_set.contains(&flag))
    };
    Some(RunDifference {
        runs: 1,
        same_actions: count as u32,
        original: next(recorded),
        ours: closest.map_or_else(|| "it never runs".to_owned(), |run| next(run)),
        after_chance: closest.is_some_and(|run| recorded.calls[..count].iter().zip(&run.calls).any(is_chance)),
        after_save: closest.is_some_and(|run| recorded.calls[..count].iter().zip(&run.calls).any(is_from_save)),
        original_before: before(recorded, tags),
        ours_before: closest.map_or_else(Vec::new, |run| before(run, our_tags)),
    })
}

fn action(game: Game, number: u16) -> Option<Action> {
    signatures(game).get(usize::from(number)).map(|signature| signature.action)
}

/// The name of a script, and whether a part of it was put off.
fn name(script: &str, kind: RunKind) -> String {
    match kind {
        RunKind::Script => script.to_owned(),
        RunKind::Piece => format!("{script}, a piece"),
    }
}
