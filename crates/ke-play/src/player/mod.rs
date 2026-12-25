//! A player made of code, who follows a route.
//!
//! It is asked before every step of the game what it does. It sees the world as the last step left it, and answers with
//! the inputs and commands that a person's hands and screens would give. It never changes anything itself.

mod company;
mod fight;
mod look;
mod things;
mod tour;
mod walk;

use std::fmt;

use ke_formats::ResRef;
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::module::Stage;
use ke_game::{Clock, Content, Output, World};
use ke_math::Vec3;
use ke_reflect::Reflect;

pub(crate) use self::tour::Tour;
use crate::route::{Expectation, Line, Policy, Route, Step};
use crate::troubles::Troubles;

/// Follows a route from its first line to its last, or to the first one that fails.
#[derive(Debug)]
pub struct Player {
    route: Route,
    /// The position of the line that is worked on.
    at: usize,
    /// What it takes to get this line done, once it has begun.
    work: Option<Box<dyn Work>>,
    /// How many steps of the game were made since the route began, and up to the beginning of this line.
    steps: u32,
    begun: u32,
    /// How to answer in conversations that no line waits for.
    policy: Option<Policy>,
    fallen: fight::Fallen,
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
    pub place: Vec3,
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

impl Sight<'_> {
    /// The member of the party that the player controls.
    fn leader(self) -> ObjectId {
        self.world.party.leader()
    }

    fn place(self) -> Vec3 {
        self.world.objects.get(self.leader()).map(|leader| leader.position()).unwrap_or_default()
    }
}

/// What the player does in a step.
#[derive(Debug, Default)]
struct Hands {
    input: StepInput,
    /// Whether this needed the developer's console.
    is_helped: bool,
}

impl Hands {
    /// Gives a command that a screen or a key gives, too.
    fn give(&mut self, command: Command) {
        self.input.commands.push(command);
    }

    /// Gives a command of the developer's console.
    fn help(&mut self, command: Command) {
        self.is_helped = true;
        self.give(command);
    }
}

/// How far a line got.
#[derive(Debug)]
enum Progress {
    /// It needs another step.
    Going,
    /// It is done, with what there is to say about it.
    Done(String),
    /// It can't be done, for this reason.
    Failed(String),
}

/// What it takes to get a line done.
trait Work: fmt::Debug + Send {
    /// Goes on with it before a step. The line began `elapsed` seconds ago.
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress;
}

impl Player {
    /// A player at the beginning of a route.
    pub fn new(route: Route) -> Self {
        Self {
            route,
            at: 0,
            work: None,
            steps: 0,
            begun: 0,
            policy: None,
            fallen: fight::Fallen::default(),
            done: Vec::new(),
            helped: Vec::new(),
            troubles: Troubles::default(),
        }
    }

    /// What the player does in the next step. Nothing any more when the route is over.
    pub fn act(&mut self, sight: Sight<'_>) -> Option<StepInput> {
        self.troubles.collect(sight.content.game(), sight.world, sight.output);
        self.fallen.look(sight);
        let mut hands = Hands::default();
        // Several lines can be done at once, such as checks. The next step of the game only follows one that isn't.
        while let Some(line) = self.route.lines.get(self.at).filter(|_| !self.has_failed()) {
            if sight.world.module.stage == Stage::Opening {
                // Nobody can do anything before the party has arrived.
                return Some(hands.input);
            }
            let line = line.clone();
            let progress = self.work(&line, sight, &mut hands);
            if hands.is_helped {
                self.helped.push(format!("line {}: {}", line.number, line.text));
                hands.is_helped = false;
            }
            let (passed, detail) = match progress {
                Progress::Going => {
                    self.steps += 1;
                    return Some(hands.input);
                }
                Progress::Done(detail) => (true, detail),
                Progress::Failed(detail) => (false, detail),
            };
            let report = self.report(line, sight, passed, detail);
            ke_log::info!("{report}");
            self.done.push(report);
            self.at += 1;
            self.work = None;
            self.begun = self.steps;
            if !hands.input.commands.is_empty() {
                // What was asked for needs a step before the next line can see what came of it.
                self.steps += 1;
                return Some(hands.input);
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

    /// The lines that used the developer's console. A person has no such help, so they prove less.
    pub fn helped(&self) -> &[String] {
        &self.helped
    }

    /// What went wrong in scripts and files on the way.
    pub fn troubles(&self) -> &Troubles {
        &self.troubles
    }

    /// Works on a line.
    fn work(&mut self, line: &Line, sight: Sight<'_>, hands: &mut Hands) -> Progress {
        let elapsed = seconds(self.steps - self.begun);
        if let Some(work) = &mut self.work {
            return work.go_on(sight, hands, elapsed);
        }
        let work: Box<dyn Work> = match &line.step {
            Step::Idle { seconds } if elapsed < *seconds => return Progress::Going,
            Step::Idle { .. } | Step::Note => return Progress::Done(String::new()),
            Step::Module { name, timeout } => {
                return wait(look::check(&Expectation::Module(*name), sight, &self.troubles), elapsed, *timeout);
            }
            Step::Expect { what, timeout } => {
                return wait(look::check(what, sight, &self.troubles), elapsed, *timeout);
            }
            Step::AutoDialogue(policy) => {
                self.policy.clone_from(policy);
                return Progress::Done(String::new());
            }
            Step::List { kinds, range } => return Progress::Done(look::list(sight, kinds, *range)),
            Step::Globals { words } => return Progress::Done(look::globals(sight.world, words)),
            Step::Script { name } => {
                hands.help(Command::RunScript { script: *name, object: sight.leader() });
                return Progress::Done(String::new());
            }
            Step::Goto { place, stop, slowly, through, timeout } => {
                Box::new(walk::Goto::new(place.clone(), *stop, *slowly, *through, *timeout, sight))
            }
            Step::Leader { companion } => return company::lead(*companion, sight, hands, elapsed),
            Step::Solo(solo) => return company::go_alone(*solo, sight, hands, elapsed),
            Step::Fight(how) => Box::new(fight::Fighting::new(how.clone(), sight, &mut self.fallen)),
            Step::Loot { wanted, timeout } => return things::loot(wanted, *timeout, sight, hands, elapsed),
            Step::Deposit { item } => return things::deposit(item, sight, hands),
            Step::CloseLoot => return things::close(sight, hands),
            Step::Equip { item } => Box::new(things::Dressing::new(item.as_deref(), sight)),
            _ => return Progress::Failed("this engine can't do that yet".to_owned()),
        };
        self.work.insert(work).go_on(sight, hands, elapsed)
    }

    fn report(&self, line: Line, sight: Sight<'_>, passed: bool, detail: String) -> LineReport {
        LineReport {
            line: line.number,
            text: line.text,
            passed,
            seconds: seconds(self.steps - self.begun),
            module: sight.world.module.name,
            place: sight.place(),
            detail,
        }
    }
}

impl fmt::Display for LineReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { line, text, passed, seconds, module, place, detail } = self;
        let result = if *passed { "done" } else { "FAILED" };
        write!(f, "line {line} {result}: {text} | {seconds:.1} s, {module} at ")?;
        write!(f, "{:.2},{:.2},{:.2}", place.x, place.y, place.z)?;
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
