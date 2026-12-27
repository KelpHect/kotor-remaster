//! A player made of code, who follows a route.
//!
//! It is asked before every step of the game what it does. It sees the world as the last step left it, and answers with
//! the inputs and commands that a person's hands and screens would give. It never changes anything itself.

mod company;
mod eyes;
mod fight;
mod habits;
mod look;
mod powers;
mod remedy;
mod ride;
mod talk;
mod things;
mod tour;
mod using;
mod walk;

use std::fmt;

use ke_formats::ResRef;
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::combat;
use ke_game::module::Stage;
use ke_game::{Clock, Content, Output, World};
use ke_math::Vec3;
use ke_reflect::Reflect;

pub(crate) use self::tour::Tour;
use crate::files::{Library, PlayError, make_step};
use crate::route::{Choice, Expectation, Line, Policy, Route, Step, Style};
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
    answers: Option<talk::Answers>,
    /// The same for a conversation that keeps the player from a line that isn't about it, and how long it has, in steps.
    stray: Option<talk::Answers>,
    interrupted: u32,
    /// For how many steps nobody of the party has stood.
    beaten: u32,
    habits: habits::Habits,
    /// How to fight when a line doesn't say it.
    style: Style,
    /// Whether the player has already done what the next line about companions says.
    has_company: bool,
    fallen: fight::Fallen,
    done: Vec<LineReport>,
    helped: Vec<String>,
    troubles: Troubles,
    /// The world from a save that takes the place of the running one before the next step.
    loaded: Option<Box<World>>,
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
            answers: None,
            stray: None,
            interrupted: 0,
            beaten: 0,
            habits: habits::Habits::default(),
            style: Style::default(),
            has_company: false,
            fallen: fight::Fallen::default(),
            done: Vec::new(),
            helped: Vec::new(),
            troubles: Troubles::default(),
            loaded: None,
        }
    }

    /// Lets the player play for one step, and gives back what he did in it. Nothing any more when the route is over.
    ///
    /// # Errors
    ///
    /// Fails when a module can't be opened.
    pub fn go_on(
        &mut self,
        world: &mut World,
        library: &mut impl Library,
        output: &mut Output,
    ) -> Result<Option<StepInput>, PlayError> {
        let content = library.module(world.module.name)?;
        let Some(input) = self.act(Sight { world, content, output }) else { return Ok(None) };
        if let Some(loaded) = self.loaded.take() {
            *world = *loaded;
        }
        make_step(world, library, &input, output)?;
        Ok(Some(input))
    }

    /// What the player does in the next step. Nothing any more when the route is over.
    pub fn act(&mut self, sight: Sight<'_>) -> Option<StepInput> {
        self.troubles.collect(sight.content.game(), sight.world, sight.output);
        self.fallen.look(sight);
        if self.work.is_some() && matches!(self.route.lines.get(self.at).map(|line| &line.step), Some(Step::Fight(_))) {
            self.fallen.skip_new();
        }
        let mut hands = Hands::default();
        if sight.world.module.stage == Stage::Opening && !self.is_over() {
            // Nobody can do anything before the party has arrived.
            return Some(hands.input);
        }
        self.work_on_lines(sight, &mut hands)?;
        self.steps += 1;
        let line = self.route.lines.get(self.at).map(|line| &line.step);
        if let Some(answers) = self.answers.as_mut().filter(|_| !matches!(line, Some(Step::Dialogue { .. }))) {
            // One that doesn't get on makes the line fail that waits for its end.
            let _ = answers.go_on(sight.world.dialogue.talk(), &mut hands);
        }
        let is_active = matches!(line, Some(Step::Goto { .. } | Step::Use { .. } | Step::Talk { .. } | Step::Fight(_)));
        self.answer_strays(is_active, sight, &mut hands);
        let mut soon = self.route.lines[self.at..].iter().take(2).map(|line| &line.step);
        let is_trading = soon.any(|step| matches!(step, Step::Trade { .. } | Step::CloseLoot));
        self.habits.go_on(is_trading, sight, &mut hands);
        if is_active {
            // The next line about companions says who comes along.
            let next = self.route.lines[self.at..].iter().find_map(|line| match &line.step {
                Step::PartySelect { companions, .. } => Some(companions.as_slice()),
                _ => None,
            });
            let has_chosen = self.habits.choose_company(next.unwrap_or_default(), sight, &mut hands);
            self.has_company |= has_chosen && next.is_some();
        }
        Some(hands.input)
    }

    /// Answers in a conversation that nobody expected. A person who wants to go on doesn't look at it for ever.
    fn answer_strays(&mut self, is_active: bool, sight: Sight<'_>, hands: &mut Hands) {
        /// How long the player waits for a line about the conversation, in seconds.
        const PATIENCE: f32 = 5.0;
        let talk = sight.world.dialogue.talk();
        if !is_active || self.answers.is_some() || talk.is_none() {
            (self.stray, self.interrupted) = (None, 0);
            return;
        }
        self.interrupted += 1;
        if seconds(self.interrupted) > PATIENCE {
            let usual = Policy { choice: Choice::First, patient: false };
            let answers = self.stray.get_or_insert_with(|| talk::Answers::new(usual));
            // One that doesn't get on is what the line says when its time is over.
            let _ = answers.go_on(talk, hands);
        }
    }

    /// Whether the party has lost: nobody of it stands any more, and no scene follows.
    fn has_lost(&mut self, sight: Sight<'_>) -> bool {
        /// How long a script may take to let a scene begin, in seconds.
        const PATIENCE: f32 = 5.0;
        let world = sight.world;
        let is_beaten =
            !world.dialogue.is_active() && world.party.members().iter().all(|member| combat::is_out(world, *member));
        self.beaten = if is_beaten { self.beaten + 1 } else { 0 };
        seconds(self.beaten) > PATIENCE
    }

    fn is_over(&self) -> bool {
        self.at == self.route.lines.len() || self.has_failed()
    }

    /// Works on one line after the other up to one that needs another step of the game. Nothing when none is left.
    fn work_on_lines(&mut self, sight: Sight<'_>, hands: &mut Hands) -> Option<()> {
        while !self.is_over() {
            let line = self.route.lines[self.at].clone();
            let progress = self.work(&line, sight, hands);
            if std::mem::take(&mut hands.is_helped) {
                self.helped.push(format!("line {}: {}", line.number, line.text));
            }
            let (passed, detail) = match progress {
                Progress::Going => return Some(()),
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
                self.begun += 1;
                return Some(());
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

    /// Whether the line before let the leader use a door to another module. He goes through as soon as it is open.
    fn has_used_a_way_out(&self) -> bool {
        let before = self.at.checked_sub(1).and_then(|at| self.route.lines.get(at));
        before.is_some_and(|line| matches!(line.step, Step::Use { .. }))
            && matches!(&self.done[..], [.., before, last] if before.module != last.module)
    }

    /// Works on a line.
    fn work(&mut self, line: &Line, sight: Sight<'_>, hands: &mut Hands) -> Progress {
        /// How long the player waits for somebody or something to appear, in seconds. A scene can play first, and the dead
        /// leave their bag after a while.
        const PATIENCE: f32 = 60.0;
        let elapsed = seconds(self.steps - self.begun);
        if self.has_lost(sight) {
            return Progress::Failed("the whole party is down".to_owned());
        }
        if let Some(work) = &mut self.work {
            return work.go_on(sight, hands, elapsed);
        }
        let work: Box<dyn Work> = match &line.step {
            Step::Idle { seconds } if elapsed < *seconds => return Progress::Going,
            Step::Idle { .. } | Step::Note => return Progress::Done(String::new()),
            Step::Module { name, timeout } => {
                return wait(
                    look::check(&Expectation::Module(*name), sight, &self.troubles, &self.fallen),
                    elapsed,
                    *timeout,
                );
            }
            Step::Expect { what, timeout } => {
                return wait(look::check(what, sight, &self.troubles, &self.fallen), elapsed, *timeout);
            }
            Step::AutoDialogue(policy) => {
                self.answers = policy.clone().map(talk::Answers::new);
                return Progress::Done(String::new());
            }
            Step::Dialogue { policy, optional, timeout } => {
                Box::new(talk::Conversation::new(policy.clone(), *optional, *timeout))
            }
            Step::Talk { tag, optional: true, .. } if !talk::can_be_called(tag, sight) => {
                return Progress::Done("nobody here wants to talk".to_owned());
            }
            Step::Talk { tag, attack, timeout, .. } => match talk::Calling::new(tag, *attack, *timeout, sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return wait(Err(problem), elapsed, timeout.min(PATIENCE)),
            },
            Step::List { kinds, range } => return Progress::Done(look::list(sight, kinds, *range)),
            Step::Sheet => return Progress::Done(look::sheet(sight)),
            Step::Globals { words } => return Progress::Done(look::globals(sight.world, words)),
            Step::Save => match World::restore(&sight.world.store()) {
                Ok(world) if world.hash() == sight.world.hash() => {
                    self.loaded = Some(Box::new(world));
                    return Progress::Done(String::new());
                }
                Ok(_) => return Progress::Failed("the save holds another world".to_owned()),
                Err(problem) => return Progress::Failed(problem.to_string()),
            },
            Step::Script { name } => {
                hands.help(Command::RunScript { script: *name, object: sight.leader() });
                return Progress::Done(String::new());
            }
            Step::Goto { through: true, .. } if self.has_used_a_way_out() => {
                return Progress::Done("the leader went through already".to_owned());
            }
            Step::Goto { place, stop, slowly, through, timeout } => {
                let goto = walk::Goto::new(place.clone(), *stop, *slowly, *through, *timeout, sight);
                Box::new(goto.fighting(self.style.clone()))
            }
            Step::Leader { companion } => return company::lead(*companion, sight, hands, elapsed),
            Step::Solo(solo) => return company::go_alone(*solo, sight, hands, elapsed),
            Step::Fight(how) => Box::new(fight::Fighting::new(how.clone(), &self.style, sight, &mut self.fallen)),
            Step::Style(style) => {
                self.style = style.clone();
                return Progress::Done(String::new());
            }
            Step::Use { tag, optional: true, .. } if sight.world.objects.by_tag(tag.as_bytes()).is_empty() => {
                return Progress::Done("it is gone".to_owned());
            }
            Step::Use { tag, holding, nth, timeout, .. } => {
                match using::Using::new(tag, holding.as_deref(), *nth, *timeout, sight) {
                    Ok(work) => Box::new(work),
                    Err(problem) => return wait(Err(problem), elapsed, timeout.min(PATIENCE)),
                }
            }
            Step::OpenDoor { tag, result } => match using::Using::open(tag, result.clone(), sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return Progress::Failed(problem),
            },
            Step::Bash { tag, timeout } => match using::Using::bash(tag, *timeout, sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return Progress::Failed(problem),
            },
            Step::Unlock { tag } => match using::Using::unlock(tag, sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return Progress::Failed(problem),
            },
            Step::LevelUp { optional } => return company::level_up(*optional, sight, hands, elapsed),
            Step::PartySelect { .. } if std::mem::take(&mut self.has_company) => {
                return Progress::Done("chosen on the way".to_owned());
            }
            Step::PartySelect { companions, timeout } => {
                return company::choose(companions, *timeout, sight, hands, elapsed);
            }
            Step::Galaxy { planet, timeout } => return company::travel(*planet, *timeout, sight, hands, elapsed),
            Step::Key(key) if key.eq_ignore_ascii_case("r") => return fight::attack(sight, hands),
            Step::Loot { wanted, timeout } => return things::loot(wanted, *timeout, sight, hands, elapsed),
            Step::Deposit { item } => return things::deposit(item, sight, hands),
            Step::CloseLoot => return things::close(sight, hands),
            Step::Trade { item, count, deal } => return things::trade(item, *count, *deal, sight, hands, elapsed),
            Step::Race { highest_gear, timeout } => Box::new(ride::Race::new(*highest_gear, *timeout)),
            Step::Turret { timeout } => Box::new(ride::Turret::new(*timeout)),
            Step::Cast { power, target } => match powers::Casting::new(power, target.as_deref(), sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return Progress::Failed(problem),
            },
            Step::Item { item, target } => match things::Applying::new(item, target.as_deref(), sight) {
                Ok(work) => Box::new(work),
                Err(problem) => return Progress::Failed(problem),
            },
            Step::Heal { below } => Box::new(remedy::Healing::new(*below)),
            Step::Equip { item, left } => Box::new(things::Dressing::new(item.as_deref(), *left, sight)),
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
