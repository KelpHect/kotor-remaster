//! A player made of code, who follows a route.
//!
//! It is asked before every step of the game what it does. It sees the world as the last step left it, and answers with
//! the inputs and commands that a person's hands and screens would give. It never changes anything itself.

mod look;

use ke_formats::ResRef;
use ke_frame::{Command, StepInput};
use ke_game::module::Stage;
use ke_game::{Clock, Content, Output, World};
use ke_reflect::Reflect;

use crate::route::{Expectation, Line, Policy, Route, Step};
use crate::troubles::Troubles;

/// Follows a route from its first line to its last, or to the first one that fails.
#[derive(Debug)]
pub struct Player {
    route: Route,
    /// The position of the line that is worked on.
    at: usize,
    /// How many steps of the game were made since the route began, and up to the beginning of this line.
    steps: u32,
    begun: u32,
    /// How to answer in conversations that no line waits for.
    policy: Option<Policy>,
    done: Vec<LineReport>,
    helped: Vec<String>,
    troubles: Troubles,
}

/// What became of a line.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct LineReport {
    /// Its number in the file.
    pub line: u32,
    /// Its text.
    pub text: String,
    /// Whether it worked.
    pub passed: bool,
    /// How long it took in the game.
    #[reflect(unit = "s")]
    pub seconds: f32,
    /// The module at its end.
    pub module: ResRef,
    /// Where the player was then.
    #[reflect(unit = "m")]
    pub place: [f32; 3],
    /// What there is to say about it.
    pub detail: String,
}

/// The world as the player finds it before a step.
#[derive(Clone, Copy, Debug)]
pub struct Sight<'a> {
    /// The state of the game.
    pub world: &'a World,
    /// What the files of its module say.
    pub content: &'a Content,
    /// What the last step told.
    pub output: &'a Output,
}

/// How far a line got.
enum Progress {
    Going,
    Done(String),
    Failed(String),
}

impl Player {
    /// A player at the beginning of a route.
    pub fn new(route: Route) -> Self {
        Self {
            route,
            at: 0,
            steps: 0,
            begun: 0,
            policy: None,
            done: Vec::new(),
            helped: Vec::new(),
            troubles: Troubles::default(),
        }
    }

    /// What the player does in the next step. Nothing any more when the route is over.
    pub fn act(&mut self, sight: Sight<'_>) -> Option<StepInput> {
        self.troubles.collect(sight.content.game(), sight.world, sight.output);
        let mut input = StepInput::default();
        if sight.world.module.stage == Stage::Opening && !self.has_failed() && self.at < self.route.lines.len() {
            // Nobody can do anything before the party has arrived.
            return Some(input);
        }
        // Several lines can be done at once, such as checks. The next step of the game only follows one that isn't.
        while let Some(line) = self.route.lines.get(self.at).filter(|_| !self.has_failed()) {
            let line = line.clone();
            let progress = self.work(&line, sight, &mut input);
            let (passed, detail) = match progress {
                Progress::Going => {
                    self.steps += 1;
                    return Some(input);
                }
                Progress::Done(detail) => (true, detail),
                Progress::Failed(detail) => (false, detail),
            };
            let report = self.report(line, sight, passed, detail);
            ke_log::info!("{}", report);
            self.done.push(report);
            self.at += 1;
            self.begun = self.steps;
            if !input.commands.is_empty() {
                // What was asked for needs a step before the next line can see what came of it.
                self.steps += 1;
                return Some(input);
            }
        }
        None
    }

    /// Whether a line failed. Nothing follows after that, because every line builds on the ones before.
    pub fn has_failed(&self) -> bool {
        self.done.last().is_some_and(|line| !line.passed)
    }

    /// Whether every line worked.
    pub fn has_passed(&self) -> bool {
        self.at == self.route.lines.len() && !self.has_failed()
    }

    /// What became of the lines up to now.
    pub fn lines(&self) -> &[LineReport] {
        &self.done
    }

    /// How many lines the route has.
    pub fn length(&self) -> usize {
        self.route.lines.len()
    }

    /// How long the player has played, in seconds of the game.
    pub fn seconds(&self) -> f32 {
        seconds(self.steps)
    }

    /// The commands of the developer's console that the route used. A person has no such help, so they prove less.
    pub fn helped(&self) -> &[String] {
        &self.helped
    }

    /// What went wrong in scripts and files on the way.
    pub fn troubles(&self) -> &Troubles {
        &self.troubles
    }

    fn work(&mut self, line: &Line, sight: Sight<'_>, input: &mut StepInput) -> Progress {
        let elapsed = seconds(self.steps - self.begun);
        match &line.step {
            Step::Idle { seconds } => {
                if elapsed < *seconds {
                    Progress::Going
                } else {
                    Progress::Done(String::new())
                }
            }
            Step::Module { name, timeout } => {
                wait(look::check(&Expectation::Module(*name), sight, &self.troubles), elapsed, *timeout)
            }
            Step::Expect { what, timeout } => wait(look::check(what, sight, &self.troubles), elapsed, *timeout),
            Step::AutoDialogue(policy) => {
                self.policy.clone_from(policy);
                Progress::Done(String::new())
            }
            Step::Note => Progress::Done(String::new()),
            Step::List { kinds, range } => Progress::Done(look::list(sight, kinds, *range)),
            Step::Globals { words } => Progress::Done(look::globals(sight.world, words)),
            Step::Script { name } => {
                let command = Command::RunScript { script: *name, object: sight.world.party.leader() };
                self.help(line, input, command)
            }
            _ => Progress::Failed("this engine can't do that yet".to_owned()),
        }
    }

    /// Gives a command that no screen gives.
    fn help(&mut self, line: &Line, input: &mut StepInput, command: Command) -> Progress {
        self.helped.push(format!("line {}: {}", line.number, line.text));
        input.commands.push(command);
        Progress::Done(String::new())
    }

    fn report(&self, line: Line, sight: Sight<'_>, passed: bool, detail: String) -> LineReport {
        let world = sight.world;
        let place = world.objects.get(world.party.leader()).map(|leader| leader.position()).unwrap_or_default();
        LineReport {
            line: line.number,
            text: line.text,
            passed,
            seconds: seconds(self.steps - self.begun),
            module: world.module.name,
            place: place.to_array(),
            detail,
        }
    }
}

impl std::fmt::Display for LineReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { line, text, passed, seconds, module, place: [x, y, z], detail } = self;
        let result = if *passed { "done" } else { "FAILED" };
        write!(f, "line {line} {result}: {text} | {seconds:.1} s, {module} at {x:.2},{y:.2},{z:.2}")?;
        if detail.is_empty() { Ok(()) } else { write!(f, " | {detail}") }
    }
}

/// The time that some steps of the game take.
fn seconds(steps: u32) -> f32 {
    steps as f32 / Clock::STEPS_PER_SECOND as f32
}

/// Something that has to become true within some time.
fn wait(result: Result<String, String>, elapsed: f32, timeout: f32) -> Progress {
    match result {
        Ok(detail) => Progress::Done(detail),
        Err(_) if elapsed < timeout => Progress::Going,
        Err(detail) => Progress::Failed(detail),
    }
}
