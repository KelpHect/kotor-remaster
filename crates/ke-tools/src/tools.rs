use std::cell::RefCell;

use ke_reflect::json::{self, Json, JsonError};
use ke_reflect::{
    Call, Change, Command, CommandError, Commands, Deadline, Describe, Kind, PartError, Reflect, Type, Value, compare,
    read_part, remove_part, write_part,
};

use crate::desk::Desk;
use crate::history::{History, Step};
use crate::{Failure, FailureKind};

/// Everything that can be asked of an engine of type `H`, and what was changed in it.
///
/// The engine makes it once, with all its parts:
///
/// ```
/// use ke_reflect::json::Json;
/// use ke_reflect::{Commands, Deadline, Reflect, commands};
/// use ke_tools::Tools;
///
/// struct Engine {
///     settings: Settings,
/// }
///
/// /// How the player wants it.
/// #[derive(Reflect)]
/// struct Settings {
///     #[reflect(range = 0.0..=1.0)]
///     volume: f32,
/// }
///
/// #[commands]
/// impl Settings {
///     /// Turns the sound off.
///     fn mute(&mut self) {
///         self.volume = 0.0;
///     }
/// }
///
/// let mut engine = Engine { settings: Settings { volume: 0.5 } };
/// let mut tools = Tools::new()
///     .with_commands(|engine: &mut Engine| &mut engine.settings)
///     .with_target("settings", |engine| &mut engine.settings, |_| {});
///
/// let deadline = Deadline::after_seconds(1.0);
/// tools.call(&mut engine, "mute", &Json::parse("{}")?, deadline)?;
/// assert_eq!(engine.settings.volume, 0.0);
/// tools.call(&mut engine, "undo", &Json::parse("{}")?, deadline)?;
/// assert_eq!(engine.settings.volume, 0.5);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Tools<H> {
    pub(crate) entries: Vec<Entry<H>>,
    pub(crate) targets: Vec<Target<H>>,
    pub(crate) history: History,
}

type Run<H> = dyn Fn(&mut H, &Call<'_>) -> Result<Value, CommandError> + Send;

/// A command of a part of the engine.
pub(crate) struct Entry<H> {
    pub about: About,
    run: Box<Run<H>>,
}

/// What callers need to know about a command.
#[derive(Clone, Copy)]
pub(crate) struct About {
    pub name: &'static str,
    pub docs: &'static str,
    pub changes: bool,
    pub arguments: Describe,
    pub answer: Describe,
}

impl<T> From<&Command<T>> for About {
    fn from(command: &Command<T>) -> Self {
        let Command { name, docs, changes, arguments, answer, .. } = *command;
        Self { name, docs, changes, arguments, answer }
    }
}

/// Content of the engine that tools read and change by path.
pub(crate) struct Target<H> {
    pub name: &'static str,
    pub ty: &'static Type,
    reach: Box<dyn (Fn(&mut H) -> &mut dyn Content) + Send>,
    rebuild: Box<dyn Fn(&mut H) + Send>,
}

impl<H> Target<H> {
    pub fn content<'a>(&self, host: &'a mut H) -> &'a mut dyn Content {
        (self.reach)(host)
    }

    /// Lets the owner make again what depends on a part that was changed by path.
    pub fn rebuild(&self, host: &mut H) {
        (self.rebuild)(host);
    }
}

/// What works for every described type.
pub(crate) trait Content {
    fn value(&self) -> Value;
    fn read(&self, path: &str) -> Result<Value, PartError>;
    fn write(&mut self, path: &str, json: &Json<'_>) -> Result<Change, PartError>;
    fn remove(&mut self, path: &str) -> Result<Change, PartError>;
    fn apply(&mut self, change: &Change) -> Result<(), PartError>;
    fn to_document(&self) -> String;
    /// What has to change so that the content becomes that of a document.
    fn changes_to_document(&self, text: &str) -> Result<Vec<Change>, JsonError>;
}

impl<T: Reflect> Content for T {
    fn value(&self) -> Value {
        Value::of(self)
    }

    fn read(&self, path: &str) -> Result<Value, PartError> {
        read_part(self, path)
    }

    fn write(&mut self, path: &str, json: &Json<'_>) -> Result<Change, PartError> {
        write_part(self, path, json)
    }

    fn remove(&mut self, path: &str) -> Result<Change, PartError> {
        remove_part(self, path)
    }

    fn apply(&mut self, change: &Change) -> Result<(), PartError> {
        change.apply(self)
    }

    fn to_document(&self) -> String {
        json::to_document(self)
    }

    fn changes_to_document(&self, text: &str) -> Result<Vec<Change>, JsonError> {
        Ok(compare(self, &json::from_document::<T>(text)?))
    }
}

impl<H> Default for Tools<H> {
    fn default() -> Self {
        Self { entries: Vec::new(), targets: Vec::new(), history: History::default() }
    }
}

impl<H: 'static> Tools<H> {
    /// Starts with the commands that every engine has.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the commands of a part of the engine.
    ///
    /// # Panics
    ///
    /// Panics when a name is taken, and when an answer isn't a struct or an enum with fields. Such an answer is always a
    /// JSON object, which can get more fields later.
    #[must_use]
    pub fn with_commands<P: Commands + 'static>(mut self, part: fn(&mut H) -> &mut P) -> Self {
        for command in P::commands() {
            let about = About::from(&command);
            assert!(
                !self.abouts().iter().any(|other| other.name == about.name),
                "two commands are called `{}`",
                about.name
            );
            assert!(
                is_object((about.answer)()),
                "the answer of `{}` is no struct; put it into one with a name",
                about.name
            );
            let run = command.run;
            self.entries.push(Entry { about, run: Box::new(move |host, call| run(part(host), call)) });
        }
        self
    }

    /// Adds content that tools read and change by path. Every change to it, also by a command, can be taken back.
    ///
    /// `rebuild` makes again what the content doesn't store and what depends on a part that was changed by path.
    ///
    /// # Panics
    ///
    /// Panics when the name is taken, and when the content isn't a struct with named fields.
    #[must_use]
    pub fn with_target<P: Reflect>(
        mut self,
        name: &'static str,
        part: fn(&mut H) -> &mut P,
        rebuild: fn(&mut P),
    ) -> Self {
        assert!(!self.targets.iter().any(|target| target.name == name), "two targets are called `{name}`");
        assert!(matches!(&P::describe().kind, Kind::Struct(fields) if fields.named), "`{name}` has no named fields");
        self.targets.push(Target {
            name,
            ty: P::describe(),
            reach: Box::new(move |host| part(host)),
            rebuild: Box::new(move |host| rebuild(part(host))),
        });
        self
    }

    /// Every command, first those that every engine has.
    pub(crate) fn abouts(&self) -> Vec<About> {
        let common = Desk::<H>::commands();
        common.iter().map(About::from).chain(self.entries.iter().map(|entry| entry.about)).collect()
    }

    /// Runs a command and remembers what it changed.
    ///
    /// # Errors
    ///
    /// Fails when there is no such command, when the arguments don't fit it, and when the command refuses.
    pub fn call(
        &mut self,
        host: &mut H,
        name: &str,
        arguments: &Json<'_>,
        deadline: Deadline,
    ) -> Result<Value, Failure> {
        let call = Call { arguments, deadline };
        let Some(about) = self.abouts().into_iter().find(|about| about.name == name) else {
            let text = format!("there is no command `{name}`; `describe` lists all");
            return Err(Failure::new(FailureKind::UnknownCommand, text));
        };
        // Undo and redo move steps that are already remembered.
        let watched = about.changes && !matches!(name, "undo" | "redo");
        let before = if watched { self.values(host) } else { Vec::new() };
        let answer = match Desk::<H>::commands().into_iter().find(|command| command.name == name) {
            Some(command) => (command.run)(&mut Desk { tools: self, host: RefCell::new(host) }, &call),
            None => {
                let entry = self.entries.iter().find(|entry| entry.about.name == name).expect("it was just found");
                (entry.run)(host, &call)
            }
        };
        // A command that fails should change nothing. What it changed all the same can be taken back, too.
        if watched {
            let after = self.values(host);
            let changes = before.iter().zip(&after).enumerate();
            let changes = changes.flat_map(|(target, (before, after))| {
                before.changes_to(after).into_iter().map(move |change| (target, change))
            });
            self.history.add(Step { what: describe_call(name, arguments), changes: changes.collect() });
        }
        answer.map_err(Failure::from)
    }

    fn values(&self, host: &mut H) -> Vec<Value> {
        self.targets.iter().map(|target| target.content(host).value()).collect()
    }
}

/// Whether every value of the type is a JSON object.
fn is_object(ty: &Type) -> bool {
    match &ty.kind {
        Kind::Struct(fields) => fields.named,
        Kind::Enum(variants) => variants.iter().all(|variant| !variant.fields.stored.is_empty()),
        _ => false,
    }
}

/// The call as people read it in the history. Long arguments are cut.
fn describe_call(name: &str, arguments: &Json<'_>) -> String {
    let mut writer = json::JsonWriter::one_line();
    writer.json(arguments);
    shorten(&format!("{name} {}", writer.finish()), 200)
}

/// The start of a text that is too long.
pub(crate) fn shorten(text: &str, longest: usize) -> String {
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}
