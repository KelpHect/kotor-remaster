//! Running scripts: the one place where the virtual machine meets the world.

pub(crate) mod basic;
mod handler;
mod table;

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::{Action, Answer, Args, Continuation, Fault, Host, Machine, Outcome, Text};

pub use handler::{Argument, Handler, Returned};
pub use table::Table;

use crate::content::Content;
use crate::object::Hook;
use crate::output::{Happening, Output};
use crate::world::World;

/// What a dialogue of K2 gives to the scripts that it starts. It stays until the next dialogue changes it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Parameters {
    /// The numbers.
    pub numbers: [i32; 5],
    /// The string.
    pub text: Text,
}

/// What a piece of game logic can reach while a step runs: the world, the content and what the step puts out.
///
/// Functions that need only a part of the world take that part instead. This is for those that run scripts, and for the
/// handlers that scripts call.
#[derive(Debug)]
pub struct Ctx<'a> {
    /// The state of the game.
    pub world: &'a mut World,
    /// What the files of the game say. It never changes during a step.
    pub content: &'a Content,
    /// What happens in this step, for everybody outside the game.
    pub output: &'a mut Output,
    machine: &'a mut Machine,
}

impl<'a> Ctx<'a> {
    /// Joins the parts for a step.
    pub fn new(world: &'a mut World, content: &'a Content, output: &'a mut Output, machine: &'a mut Machine) -> Self {
        Self { world, content, output, machine }
    }

    /// The object whose script runs, `OBJECT_SELF` in its source.
    pub fn caller(&self) -> ObjectId {
        self.machine.object()
    }

    /// Runs a script at once and gives back the number it returned. Inside a handler it runs inside the script that
    /// called the handler. An empty name does nothing, as in the original (K1 0x005d45d0).
    pub fn run(&mut self, script: ResRef, object: ObjectId) -> Option<i32> {
        if script.is_empty() {
            return None;
        }
        let Some(program) = self.content.script(script) else {
            self.output.missing(script);
            return None;
        };
        self.output.record(|| Happening::Script { script, object });
        let program = Arc::clone(program);
        self.enter(|machine, host| machine.run(host, &program, object)).returned()
    }

    /// Runs the script that an object has for `hook`, if it has one.
    pub fn run_hook(&mut self, object: ObjectId, hook: Hook) -> Option<i32> {
        let script = self.world.objects.get(object)?.hooks.get(hook)?;
        self.run(script, object)
    }

    /// Goes on with a piece of a script that was put off.
    pub fn resume(&mut self, piece: Continuation, object: ObjectId) {
        self.output.record(|| Happening::Piece { script: piece.program.name(), object });
        self.enter(|machine, host| machine.resume(host, piece, object));
    }

    fn enter(&mut self, run: impl FnOnce(&mut Machine, &mut Stage<'_>) -> Outcome) -> Outcome {
        let mut stage = Stage { world: self.world, content: self.content, output: self.output };
        let outcome = run(self.machine, &mut stage);
        if let Err(error) = &outcome.result {
            self.output.failed(error.clone());
        }
        self.output.record(|| Happening::End);
        outcome
    }
}

/// The context without the machine, which lends itself out while it runs.
struct Stage<'a> {
    world: &'a mut World,
    content: &'a Content,
    output: &'a mut Output,
}

impl Host for Stage<'_> {
    fn action(&mut self, machine: &mut Machine, action: Action, args: &Args) -> Result<Answer, Fault> {
        self.output.record(|| Happening::Action(action));
        let handler = Table::of(self.content.game()).get(action);
        let handler = handler.ok_or(Fault::Refused("no handler is written for it".into()))?;
        let position = machine.position().unwrap_or_default();
        let answer = handler(&mut Ctx { world: self.world, content: self.content, output: self.output, machine }, args);
        self.output.record(|| {
            let arguments = args.list().to_vec();
            Happening::Answer { action, position, arguments, answer: answer.as_ref().ok().cloned() }
        });
        answer
    }
}
