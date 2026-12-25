use std::cell::RefCell;
use std::fs;

use ke_reflect::json::{self, AnyJson};
use ke_reflect::{Change, CommandError, Reflect, Type, Value, commands};

use crate::history::Step;
use crate::tools::{About, Target, Tools, shorten};

/// Characters of a value in a list. Enough to see what it is.
const GLIMPSE: usize = 120;

/// The commands that every engine has, on the engine and its list of commands.
pub(crate) struct Desk<'a, H> {
    pub tools: &'a mut Tools<H>,
    /// Queries read the content through the same way as commands change it.
    pub host: RefCell<&'a mut H>,
}

/// What `describe` answers.
#[derive(Reflect)]
enum Description {
    /// Everything there is.
    All {
        entries: Vec<Listed>,
        /// The `cursor` for the rest of the list, if there is more.
        next: Option<String>,
    },
    /// A command or a query.
    Command {
        name: String,
        about: String,
        /// Whether it changes something.
        changes: bool,
        /// The JSON Schema of its arguments.
        arguments: AnyJson,
        /// The JSON Schema of its answer.
        answer: AnyJson,
    },
    /// Content that `read` and `change` reach by path.
    Target {
        name: String,
        /// The JSON Schema of its type. The types inside are only named; `describe` knows them, too.
        schema: AnyJson,
    },
    /// A type.
    Type {
        name: String,
        /// Its JSON Schema. The types inside are only named.
        schema: AnyJson,
    },
}

/// Something that can be asked or changed.
#[derive(Reflect)]
struct Listed {
    name: String,
    kind: ListedKind,
    /// The first sentence of its documentation.
    about: String,
}

#[derive(Reflect)]
enum ListedKind {
    /// Answers and changes nothing.
    Query,
    /// Changes something.
    Command,
    /// Content that `read` and `change` reach by path.
    Target,
}

/// A value as JSON.
#[derive(Reflect)]
struct Found {
    value: AnyJson,
}

/// The parts of a value, one level down.
#[derive(Reflect)]
struct Parts {
    parts: Vec<Part>,
    /// How many there are altogether.
    count: u32,
    /// The `cursor` for the rest of the list, if there is more.
    next: Option<String>,
}

#[derive(Reflect)]
struct Part {
    path: String,
    /// The start of its content.
    value: String,
}

/// What a change by path did.
#[derive(Reflect)]
struct Changed {
    path: String,
    /// Null when the part is new.
    before: Option<AnyJson>,
    /// Null when the part was taken out.
    after: Option<AnyJson>,
}

/// The command that was taken back or repeated.
#[derive(Reflect)]
struct Moved {
    command: String,
    /// How many parts got another value.
    parts: u32,
}

/// What was changed, the newest first.
#[derive(Reflect)]
struct Steps {
    steps: Vec<StepLine>,
    /// The `cursor` for the rest of the list, if there is more.
    next: Option<String>,
}

#[derive(Reflect)]
struct StepLine {
    command: String,
    /// The first parts that it changed.
    changes: Vec<String>,
    /// How many parts it changed.
    count: u32,
}

/// A file that was written or read.
#[derive(Reflect)]
struct FileReport {
    file: String,
    /// How many parts of the target got another value.
    changed: u32,
}

#[commands]
impl<H: 'static> Desk<'_, H> {
    /// Lists everything that can be asked, or describes one command, target or type with units and allowed values.
    fn describe(
        &self,
        /// The name of a command, a target or a type. Without it, everything is listed.
        #[reflect(default)]
        name: Option<String>,
        /// How many entries to list at most.
        #[reflect(default = 100, range = 1..=1000)]
        limit: u32,
        /// `next` of the answer before, to go on with the list.
        #[reflect(default)]
        cursor: Option<String>,
    ) -> Result<Description, CommandError> {
        let Some(name) = name else {
            let commands = self.tools.abouts().into_iter().map(|about| Listed {
                name: about.name.to_owned(),
                kind: if about.changes { ListedKind::Command } else { ListedKind::Query },
                about: first_sentence(about.docs),
            });
            let targets = self.tools.targets.iter().map(|target| Listed {
                name: target.name.to_owned(),
                kind: ListedKind::Target,
                about: first_sentence(target.ty.docs),
            });
            let (entries, next) = page(commands.chain(targets).collect(), limit, cursor.as_deref())?;
            return Ok(Description::All { entries, next });
        };
        if let Some(About { docs, changes, arguments, answer, .. }) =
            self.tools.abouts().into_iter().find(|about| about.name == name)
        {
            let (arguments, answer) = (schema(json::schema(arguments())), schema(json::schema(answer())));
            return Ok(Description::Command { name, about: docs.to_owned(), changes, arguments, answer });
        }
        if let Some(target) = self.tools.targets.iter().find(|target| target.name == name) {
            return Ok(Description::Target { name, schema: schema(json::schema_alone(target.ty)) });
        }
        let ty = self.types().into_iter().find(|ty| ty.name == name);
        let ty = ty.ok_or_else(|| format!("there is no command, target or type `{name}`; `describe` lists all"))?;
        Ok(Description::Type { name, schema: schema(json::schema_alone(ty)) })
    }

    /// Reads a part of a target.
    fn read(
        &self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The way to the part, such as `objects[17].effects[2].damage`. The whole target without it.
        #[reflect(default)]
        path: String,
        /// How many characters the answer may have.
        #[reflect(default = 20_000, range = 1..=10_000_000)]
        longest: u32,
    ) -> Result<Found, CommandError> {
        let value = self.value(&target, &path)?.to_string();
        if value.len() > longest as usize {
            let length = value.len();
            return Err(
                format!("the value has {length} characters; ask for its `parts` and read those you need").into()
            );
        }
        Ok(Found { value: AnyJson::new(value).expect("a value is written as JSON") })
    }

    /// Lists the parts of a value, each with its path and the start of its content.
    fn parts(
        &self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The way to the value. The whole target without it.
        #[reflect(default)]
        path: String,
        /// How many parts to list at most.
        #[reflect(default = 50, range = 1..=1000)]
        limit: u32,
        /// `next` of the answer before, to go on with the list.
        #[reflect(default)]
        cursor: Option<String>,
    ) -> Result<Parts, CommandError> {
        let parts = self.value(&target, &path)?.parts(&path);
        let count = parts.len() as u32;
        let (parts, next) = page(parts, limit, cursor.as_deref())?;
        let line = |(path, value): (String, Value)| Part { path, value: shorten(&value.to_string(), GLIMPSE) };
        Ok(Parts { parts: parts.into_iter().map(line).collect(), count, next })
    }

    /// Gives a part of a target a new value, or adds an entry to a map or an item to the end of a list.
    fn change(
        &mut self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The way to the part. `lights[3]` adds a light when there are three.
        path: String,
        /// The new value, of the type that `describe` gives for the part.
        value: AnyJson,
    ) -> Result<Changed, CommandError> {
        let (target, host) = self.target(&target)?;
        let change = target.content(host).write(&path, &value.parse())?;
        target.rebuild(host);
        Ok(Changed::from(change))
    }

    /// Takes an item out of a list, or an entry out of a map or set.
    fn remove(
        &mut self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The way to the item or entry.
        path: String,
    ) -> Result<Changed, CommandError> {
        let (target, host) = self.target(&target)?;
        let change = target.content(host).remove(&path)?;
        target.rebuild(host);
        Ok(Changed::from(change))
    }

    /// Takes back the last command that changed a target.
    fn undo(&mut self) -> Result<Moved, CommandError> {
        let step = self.tools.history.done.pop_back().ok_or("nothing was changed")?;
        let changes = step.changes.iter().rev().map(|(target, change)| (*target, change.clone().reversed())).collect();
        let result = self.apply(&step, changes);
        let history = &mut self.tools.history;
        if result.is_ok() {
            history.undone.push(step)
        } else {
            history.done.push_back(step)
        }
        result
    }

    /// Repeats the last command that was taken back.
    fn redo(&mut self) -> Result<Moved, CommandError> {
        let step = self.tools.history.undone.pop().ok_or("nothing was taken back since the last change")?;
        let result = self.apply(&step, step.changes.clone());
        let history = &mut self.tools.history;
        if result.is_ok() {
            history.done.push_back(step)
        } else {
            history.undone.push(step)
        }
        result
    }

    /// Lists the commands that changed a target, the newest first. `undo` takes them back in this order.
    fn history(
        &self,
        /// How many commands to list at most.
        #[reflect(default = 20, range = 1..=500)]
        limit: u32,
        /// `next` of the answer before, to go on with the list.
        #[reflect(default)]
        cursor: Option<String>,
    ) -> Result<Steps, CommandError> {
        let (steps, next) = page(self.tools.history.done.iter().rev().collect(), limit, cursor.as_deref())?;
        let line = |step: &Step| StepLine {
            command: step.what.clone(),
            changes: step.changes.iter().take(5).map(|(_, change)| shorten(&change.to_string(), GLIMPSE)).collect(),
            count: step.changes.len() as u32,
        };
        Ok(Steps { steps: steps.into_iter().map(line).collect(), next })
    }

    /// Writes a target to a JSON file that `import` reads again.
    fn export(
        &mut self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The file. An existing one is replaced.
        file: String,
    ) -> Result<FileReport, CommandError> {
        let (target, host) = self.target(&target)?;
        let text = target.content(host).to_document();
        fs::write(&file, text).map_err(|error| format!("{file}: {error}"))?;
        Ok(FileReport { file, changed: 0 })
    }

    /// Gives a target the content of a JSON file that `export` or a person has written.
    fn import(
        &mut self,
        /// The name of a target, as `describe` lists it.
        target: String,
        /// The file.
        file: String,
    ) -> Result<FileReport, CommandError> {
        let text = fs::read_to_string(&file).map_err(|error| format!("{file}: {error}"))?;
        let (target, host) = self.target(&target)?;
        let changes = target.content(host).changes_to_document(&text).map_err(|error| {
            let problems = error.problems.iter().map(|problem| format!("{file}, {problem}"));
            problems.collect::<Vec<_>>().join("\n")
        })?;
        for change in &changes {
            target.content(host).apply(change)?;
        }
        target.rebuild(host);
        Ok(FileReport { file, changed: changes.len() as u32 })
    }
}

impl<H: 'static> Desk<'_, H> {
    fn target(&mut self, name: &str) -> Result<(&Target<H>, &mut H), CommandError> {
        Ok((find(&self.tools.targets, name)?, self.host.get_mut()))
    }

    fn value(&self, target: &str, path: &str) -> Result<Value, CommandError> {
        let target = find(&self.tools.targets, target)?;
        Ok(target.content(&mut self.host.borrow_mut()).read(path)?)
    }

    /// The types of all targets, arguments and answers.
    fn types(&self) -> Vec<&'static Type> {
        let commands = self.tools.abouts().into_iter().flat_map(|about| [(about.answer)(), (about.arguments)()]);
        let roots = self.tools.targets.iter().map(|target| target.ty).chain(commands);
        roots.flat_map(Type::definitions).collect()
    }

    /// Makes the changes of a step, or none of them when one doesn't fit any more.
    fn apply(&mut self, step: &Step, changes: Vec<(usize, Change)>) -> Result<Moved, CommandError> {
        let host = self.host.get_mut();
        let targets = &self.tools.targets;
        for (number, (target, change)) in changes.iter().enumerate() {
            if let Err(error) = targets[*target].content(host).apply(change) {
                for (target, change) in changes[..number].iter().rev() {
                    let back = targets[*target].content(host).apply(&change.clone().reversed());
                    back.expect("a change that was just made can be taken back");
                }
                let name = targets[*target].name;
                return Err(
                    format!("`{}` doesn't fit any more, because {name} has changed since: {error}", step.what).into()
                );
            }
        }
        targets
            .iter()
            .enumerate()
            .filter(|(number, _)| changes.iter().any(|(target, _)| target == number))
            .for_each(|(_, target)| target.rebuild(host));
        Ok(Moved { command: step.what.clone(), parts: changes.len() as u32 })
    }
}

impl From<Change> for Changed {
    fn from(change: Change) -> Self {
        let json = |value: Option<Value>| {
            value.map(|value| AnyJson::new(value.to_string()).expect("a value is written as JSON"))
        };
        Self { path: change.path, before: json(change.before), after: json(change.after) }
    }
}

fn find<'a, H>(targets: &'a [Target<H>], name: &str) -> Result<&'a Target<H>, CommandError> {
    targets.iter().find(|target| target.name == name).ok_or_else(|| {
        let names: Vec<&str> = targets.iter().map(|target| target.name).collect();
        let known = if names.is_empty() {
            "this engine has none".to_owned()
        } else {
            format!("there are {}", names.join(", "))
        };
        format!("there is no target `{name}`; {known}").into()
    })
}

fn schema(text: String) -> AnyJson {
    AnyJson::new(text).expect("a schema is JSON")
}

/// The part of a list that was asked for, and the cursor for the rest. The cursor is the position in the list.
fn page<T>(items: Vec<T>, limit: u32, cursor: Option<&str>) -> Result<(Vec<T>, Option<String>), CommandError> {
    let start: usize = match cursor {
        None => 0,
        Some(cursor) => cursor.parse().map_err(|_| format!("`{cursor}` isn't a cursor of an earlier answer"))?,
    };
    let end = start.saturating_add(limit as usize);
    let next = (end < items.len()).then(|| end.to_string());
    Ok((items.into_iter().skip(start).take(limit as usize).collect(), next))
}

/// The documentation up to the first full stop at the end of a word, on one line.
fn first_sentence(docs: &str) -> String {
    let paragraph = docs.split("\n\n").next().unwrap_or_default().replace('\n', " ");
    paragraph.split_once(". ").map_or(paragraph.clone(), |(sentence, _)| format!("{sentence}."))
}
