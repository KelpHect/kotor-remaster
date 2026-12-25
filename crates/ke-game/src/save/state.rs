//! What goes on in the world, in the form of the original's saves: variables, tasks and events.

use ke_formats::ResRef;
use ke_formats::gff::Struct;
use ke_frame::ObjectId;
use ke_script::Continuation;

use super::numbers::Numbers;
use crate::clock::Clock;
use crate::content::Content;
use crate::event::{Event, Sense, Signal, What};
use crate::object::Locals;
use crate::task::{Task, Tasks};

/// The variables that scripts keep on an object, the area or the module (K1 0x0059b250, K2 0x005e9510).
pub(super) fn read_variables(from: &Struct) -> Locals {
    let list = |label: &str| from.structure("SWVarTable").map(|table| table.list(label)).unwrap_or_default().iter();
    Locals::from_parts(
        list("BitArray").map(|word| word.u32("Variable").unwrap_or_default()),
        list("ByteArray").map(|number| number.u8("Variable").unwrap_or_default()),
    )
}

/// What an object is about to do, as the original numbers it (K1 0x0057f4a0).
mod action {
    pub(super) const PLAY_SOUND: u32 = 23;
    pub(super) const WAIT: u32 = 30;
    pub(super) const DO_COMMAND: u32 = 37;
}

/// The tasks of an object (K1 0x004cc7e0, K2 0x00540410). What this engine can't do yet is left out. How long it has been at
/// the first one isn't saved.
pub(super) fn read_tasks(from: &Struct, content: &Content, numbers: &Numbers) -> Tasks {
    let mut tasks = Tasks::default();
    for entry in from.list("ActionList") {
        let id = entry.u32("ActionId");
        // Both games misspell the label.
        let first = entry.list("Paramaters").first();
        let task = match id {
            Some(action::DO_COMMAND) => {
                first.and_then(|first| read_script(first.structure("Value")?, content, numbers)).map(Task::Do)
            }
            Some(action::WAIT) => {
                first.and_then(|first| first.f32("Value")).map(|seconds| Task::Wait((seconds * 1000.0) as u64))
            }
            Some(action::PLAY_SOUND) => {
                first.and_then(|first| ResRef::from_bytes(first.string("Value")?)).map(Task::Sound)
            }
            _ => None,
        };
        match task {
            Some(task) => tasks.push(task),
            None => ke_log::debug!("a task with the number {id:?} is left out"),
        }
    }
    tasks
}

/// A piece of a script that waits. Its code is in the save as well.
fn read_script(from: &Struct, content: &Content, numbers: &Numbers) -> Option<Continuation> {
    let piece = Continuation::from_save(from, |name| content.script(name).cloned())?;
    Some(numbers.find_in_script(piece))
}

/// The kinds of events (K1 0x004afea0).
mod event {
    pub(super) const RUN: u32 = 1;
    pub(super) const SIGNAL: u32 = 10;
    pub(super) const DESTROY: u32 = 11;
}

/// What an object can hear of, as scripts and the original number it (K1 0x004fece0, 0x0050d6c0).
mod signal {
    pub(super) const HEARTBEAT: u16 = 0;
    pub(super) const NOTICED: u16 = 1;
    pub(super) const USER_DEFINED: u16 = 11;
    pub(super) const ENTER: u16 = 12;
    pub(super) const EXIT: u16 = 13;
    pub(super) const PLAYER_ENTER: u16 = 14;
    pub(super) const MODULE_LOAD: u16 = 17;
}

/// How a creature noticed another or lost it, in the order of the original's numbers (K1 0x00502ac0).
const SENSES: [Sense; 4] = [Sense::Heard, Sense::Inaudible, Sense::Seen, Sense::Vanished];

/// Everything that waits for its time (K1 0x004afea0, K2 0x00520190). What this engine can't do yet is left out.
pub(super) fn read_events(from: &Struct, content: &Content, clock: &Clock, numbers: &Numbers) -> Vec<Event> {
    let object = |from: &Struct, label: &str| numbers.find(from.u32(label).map_or(ObjectId::INVALID, ObjectId::new));
    let entry = |from: &Struct| {
        let (caller, target) = (object(from, "CallerId"), object(from, "ObjectId"));
        let data = from.structure("EventData");
        let what = match from.u32("EventId") {
            Some(event::RUN) => What::Run(read_script(data?, content, numbers)?),
            Some(event::SIGNAL) => What::Signal(read_signal(&ke_script::Event::from_save(data?), caller, numbers)?),
            Some(event::DESTROY) => What::Destroy,
            _ => return None,
        };
        let due = clock.moment(["Day", "Time"].map(|label| from.u32(label).unwrap_or_default()));
        Some(Event { due, caller, target, what })
    };
    let read = |from: &Struct| {
        let event = entry(from);
        if event.is_none() {
            ke_log::debug!("an event with the number {:?} is left out", from.u32("EventId"));
        }
        event
    };
    from.list("EventQueue").iter().filter_map(read).collect()
}

fn read_signal(from: &ke_script::Event, caller: ObjectId, numbers: &Numbers) -> Option<Signal> {
    let int = from.ints.first().copied();
    let object = || from.objects.first().map(|object| numbers.find(*object));
    Some(match from.kind {
        signal::HEARTBEAT => Signal::Heartbeat,
        signal::NOTICED => Signal::Noticed(object()?, *SENSES.get(usize::try_from(int?).ok()?)?),
        signal::USER_DEFINED => Signal::UserDefined(int?),
        signal::ENTER => Signal::Enter(caller),
        signal::EXIT => Signal::Exit(caller),
        signal::PLAYER_ENTER => Signal::PlayerEnter(object()?),
        signal::MODULE_LOAD => Signal::ModuleLoad,
        _ => return None,
    })
}
