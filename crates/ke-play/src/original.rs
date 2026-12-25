//! Recordings of the original games: which scripts ran, and which actions they called, in their order.
//!
//! `engine/tests/fixtures/retail_traces` holds some of modules of the first game. A program that watched the original wrote
//! them while a module opened. They name a script only by the length of its code, if at all, and an action by its number.
//!
//! The original gives its objects turns until the time of a frame is over, and creatures think at random moments, so its
//! runs come in another order each time. But what one run of a script calls depends only on what the actions answer it.
//! So each recorded run is compared with the run of the same script in our engine that is most like it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ke_formats::{Game, ResRef, ResType};
use ke_frame::StepInput;
use ke_game::{Clock, Content, Happening, Output};
use ke_reflect::Reflect;
use ke_reflect::json::{Json, JsonValue};
use ke_script::{Action, signatures};

use crate::files::{Library, PlayError, make_step};
use crate::start::Start;

/// The number of the action `ExecuteScript` in both games.
const EXECUTE_SCRIPT: u16 = 8;

/// A recording of the original.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalRecording {
    /// The module it is from.
    pub module: ResRef,
    /// How long it took, in seconds.
    pub seconds: f32,
    runs: Vec<Run>,
}

/// The actions between the start of one script and that of the next. When a script starts another one, what it does
/// afterwards belongs to the run of that one: nothing tells when a script ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Run {
    /// The length of the code in bytes, unless the recording doesn't tell it.
    length: Option<usize>,
    /// The numbers of the actions. `ExecuteScript` is left out, because some recordings have it before the script that it
    /// starts, some behind it, and some not at all.
    actions: Vec<u16>,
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
    /// Each script that the original ran.
    pub scripts: Vec<ScriptComparison>,
}

/// How the runs of a script in a recording compare with ours.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct ScriptComparison {
    /// The script. Several names when their code has the same length and none of them ran in our engine.
    pub script: String,
    /// How often it ran in the recording.
    pub recorded: u32,
    /// How often it ran in our engine in the same time.
    pub ours: u32,
    /// How many of the recorded runs called the same actions as one of ours.
    pub same: u32,
    /// The first recorded run that none of ours is like.
    pub difference: Option<RunDifference>,
}

/// Where a run of a script went another way than in the original.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct RunDifference {
    /// How many actions were the same.
    pub same_actions: u32,
    /// The last ones of them.
    pub after: Vec<String>,
    /// What the original called next.
    pub original: String,
    /// What ours called next.
    pub ours: String,
    /// Whether the script had asked for a random number before. Then chance can be the reason.
    pub after_chance: bool,
}

impl OriginalRecording {
    /// Reads a recording: one event in each line, as JSON. The module is needed when the first line doesn't name it.
    ///
    /// # Errors
    ///
    /// Fails when a line isn't an event, or when nobody names the module.
    pub fn read(text: &str, module: Option<ResRef>) -> Result<Self, String> {
        let (mut runs, mut goes_on): (Vec<Run>, bool) = (Vec::new(), false);
        let (mut module, mut first, mut last) = (module, None, 0.0);
        for line in text.lines() {
            let event = Json::parse(line).map_err(|error| error.to_string())?;
            let payload = event.get("payload");
            let number_in = |name: &str| payload.and_then(|payload| number(payload.get(name)?));
            match event.get("kind").and_then(Json::as_text).ok_or("an event without a kind")? {
                "header" => {
                    let modules = payload.and_then(|payload| payload.get("modules"));
                    module = module.or(modules.and_then(|modules| ResRef::new(modules.items().first()?.as_text()?)));
                }
                // The original takes the next piece of its work before it starts a script.
                "kotor.command" => goes_on = false,
                "kotor.exec" => {
                    let length = number_in("length").ok_or("a script without a length")? as usize;
                    runs.push(Run { length: Some(length), actions: Vec::new() });
                    goes_on = true;
                }
                "kotor.action" => {
                    let action = number_in("action").ok_or("an action without a number")? as u16;
                    if action == EXECUTE_SCRIPT {
                        continue;
                    }
                    if !goes_on {
                        runs.push(Run::default());
                        goes_on = true;
                    }
                    runs.last_mut().expect("there is one").actions.push(action);
                }
                _ => {}
            }
            if let Some(time) = event.get("t_mono_ns").and_then(number) {
                first.get_or_insert(time);
                last = time;
            }
        }
        let module = module.ok_or("the recording doesn't name its module")?;
        Ok(Self { module, seconds: ((last - first.unwrap_or(last)) / 1e9) as f32, runs })
    }

    /// Whether any script is in it.
    pub fn has_scripts(&self) -> bool {
        !self.runs.is_empty()
    }

    /// Plays the same module and compares the runs of every script.
    ///
    /// # Errors
    ///
    /// Fails when the module can't be opened.
    pub fn compare(&self, library: &mut impl Library) -> Result<Comparison, PlayError> {
        let game = library.module(self.module)?.game();
        let ours = self.play(library, game)?;
        let none = OurScript::default();
        let mut scripts: BTreeMap<String, ScriptComparison> = BTreeMap::new();
        for recorded in &self.runs {
            let (name, candidates): (String, Vec<&Run>) = match recorded.length {
                Some(length) => {
                    let script = ours.scripts.get(&length).unwrap_or(&none);
                    (script.name(length), script.runs.iter().collect())
                }
                None => {
                    let runs = ours
                        .scripts
                        .iter()
                        .flat_map(|(length, script)| script.runs.iter().map(move |run| (length, script, run)));
                    let closest = runs.max_by_key(|(_, _, run)| likeness(recorded, run));
                    let name =
                        closest.map_or_else(|| "a script".to_owned(), |(length, script, _)| script.name(*length));
                    (name, closest.into_iter().map(|(_, _, run)| run).collect())
                }
            };
            let script = scripts.entry(name.clone()).or_insert_with(|| ScriptComparison {
                script: name,
                recorded: 0,
                ours: candidates.len() as u32,
                same: 0,
                difference: None,
            });
            script.recorded += 1;
            match difference(game, recorded, &candidates) {
                None => script.same += 1,
                Some(difference) => {
                    script.difference.get_or_insert(difference);
                }
            }
        }
        let scripts: Vec<ScriptComparison> = scripts.into_values().collect();
        let same = scripts.iter().map(|script| script.same).sum();
        Ok(Comparison { module: self.module, runs: self.runs.len() as u32, same, scripts })
    }

    /// Lets our engine do the same.
    fn play(&self, library: &mut impl Library, game: Game) -> Result<Ours, PlayError> {
        // The original spreads the first turns over many frames, so ours gets a little more time.
        let steps = ((self.seconds + 2.0) * Clock::STEPS_PER_SECOND as f32) as u32;
        let mut world = Start::Campaign(self.module).world(library, Path::new(""), 1)?;
        let mut ours = Ours { scripts: OurScript::all(library.module(self.module)?) };
        let mut output = Output::recording();
        let mut run = Run::default();
        for _ in 0..steps {
            make_step(&mut world, library, &StepInput::default(), &mut output)?;
            let content = library.module(world.module.name)?;
            for happening in output.happenings() {
                match happening {
                    Happening::Script { script, .. } | Happening::Piece { script, .. } => {
                        ours.note(std::mem::take(&mut run));
                        let length = content.script(*script).map_or(0, |program| program.code().len());
                        run.length = Some(length);
                        ours.scripts.entry(length).or_default().ran.insert(*script);
                    }
                    Happening::Action(Action::ExecuteScript) => {}
                    Happening::Action(action) => {
                        let number = signatures(game).iter().position(|other| other.action == *action);
                        let number = number.expect("the game declares every action it can call") as u16;
                        run.actions.push(number);
                    }
                }
            }
        }
        ours.note(run);
        Ok(ours)
    }
}

/// What our engine did in a module.
struct Ours {
    /// Its scripts by the length of their code.
    scripts: BTreeMap<usize, OurScript>,
}

/// The scripts with one length.
#[derive(Default)]
struct OurScript {
    names: BTreeSet<ResRef>,
    /// Those of them that ran.
    ran: BTreeSet<ResRef>,
    runs: Vec<Run>,
}

impl Ours {
    fn note(&mut self, run: Run) {
        if let Some(length) = run.length {
            self.scripts.entry(length).or_default().runs.push(run);
        }
    }
}

impl OurScript {
    /// The scripts of a module by the length of their code.
    fn all(content: &Content) -> BTreeMap<usize, Self> {
        let mut scripts: BTreeMap<usize, Self> = BTreeMap::new();
        for id in content.ids().filter(|id| id.kind == ResType::NCS) {
            if let Some(program) = content.script(id.name) {
                scripts.entry(program.code().len()).or_default().names.insert(id.name);
            }
        }
        scripts
    }

    fn name(&self, length: usize) -> String {
        let names = if self.ran.is_empty() { &self.names } else { &self.ran };
        let names: Vec<&str> = names.iter().map(ResRef::as_str).collect();
        if names.is_empty() { format!("a script of {length} bytes") } else { names.join(" or ") }
    }
}

/// How many actions two runs have in common from the start, and whether they end there both.
fn likeness(a: &Run, b: &Run) -> (usize, bool) {
    let same = a.actions.iter().zip(&b.actions).take_while(|(a, b)| a == b).count();
    (same, same == a.actions.len() && same == b.actions.len())
}

/// How a recorded run differs from the one of ours that is most like it. Nothing when one is the same.
fn difference(game: Game, recorded: &Run, ours: &[&Run]) -> Option<RunDifference> {
    let closest = ours.iter().max_by_key(|run| likeness(recorded, run));
    let (count, is_same) = closest.map_or((0, false), |run| likeness(recorded, run));
    if is_same {
        return None;
    }
    let next = |run: &Run| run.actions.get(count).map_or_else(|| "it ends".to_owned(), |number| name(game, *number));
    let before = &recorded.actions[..count];
    let is_chance = |number: &u16| matches!(action(game, *number), Some(Action::Random | Action::d20 | Action::d100));
    Some(RunDifference {
        same_actions: count as u32,
        after: before[count.saturating_sub(3)..].iter().map(|number| name(game, *number)).collect(),
        original: next(recorded),
        ours: closest.map_or_else(|| "it never runs".to_owned(), |run| next(run)),
        after_chance: before.iter().any(is_chance),
    })
}

fn action(game: Game, number: u16) -> Option<Action> {
    signatures(game).get(usize::from(number)).map(|signature| signature.action)
}

fn name(game: Game, number: u16) -> String {
    action(game, number).map_or_else(|| format!("action {number}"), |action| action.to_string())
}

fn number(json: &Json<'_>) -> Option<f64> {
    if let JsonValue::Number(number) = &json.value { number.parse().ok() } else { None }
}
