//! What happens later: every delayed piece of a script and every message to an object waits in one queue.

use std::collections::VecDeque;
use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::{Action, Continuation, Text};

use crate::ai;
use crate::clock::Time;
use crate::combat;
use crate::dialogue;
use crate::door;
use crate::effect;
use crate::encounter;
use crate::item;
use crate::module;
use crate::object::remains::{self, End};
use crate::object::touch::{self, Touch};
use crate::object::{Hook, ObjectType};
use crate::power;
use crate::script::{Ctx, Table};
use crate::trap;
use crate::trigger;

/// The queue, ordered by time. Events of the same moment stay in the order in which they were posted
/// (K1 0x004afdb0).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Events {
    waiting: VecDeque<Event>,
}

/// Something that happens to an object at a set time.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "WorldEvent")]
pub struct Event {
    /// When.
    pub due: Time,
    /// Who caused it.
    pub caller: ObjectId,
    /// Whom it happens to. When it is gone by then, nothing happens.
    pub target: ObjectId,
    /// What.
    pub what: What,
}

/// What can happen to an object.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum What {
    /// A piece of a script goes on: `DelayCommand` and `AssignCommand`.
    Run(Continuation),
    /// It hears of something and runs its script for that.
    Signal(Signal),
    /// An effect comes to it or ends.
    Effect(effect::Change),
    /// A power arrives that it has cast.
    Power(power::Arrival),
    /// It is dead or broken long enough, and is taken out of the world.
    Destroy,
    /// A script takes it out of the world.
    Vanish,
    /// It is opened, when it is a door. A lock doesn't matter any more.
    Open,
    /// It is closed, when it is a door.
    Close,
}

/// Something an object hears of.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Signal {
    /// It is time for its heartbeat script.
    Heartbeat,
    /// It noticed or lost a creature.
    Noticed(ObjectId, Sense),
    /// A script sent it a number.
    UserDefined(i32),
    /// A creature came in.
    Enter(ObjectId),
    /// A creature left.
    Exit(ObjectId),
    /// The module is loaded.
    ModuleLoad,
    /// The player's character arrived in the module.
    PlayerEnter(ObjectId),
    /// A creature clicked it, or walked up to it to go through.
    Click(ObjectId),
    /// This closed door is in its way.
    Blocked(ObjectId),
    /// The picture is dark, and the crossing that this creature began goes on.
    Cross(ObjectId, u8),
    /// The player's character has a new level.
    PlayerLevelUp(ObjectId),
    /// The last creature that an encounter brought in is dead.
    Exhausted,
    /// Something of a fight happens to it.
    Combat(combat::News),
    /// Somebody did something to it, as one does with doors and boxes.
    Touched(Touch),
    /// Somebody has made it harmless, when it is a mine.
    Disarmed,
    /// K2: a mine that somebody has put on its lock does something.
    Charge(trap::Charge),
    /// Something happened to an item.
    Item(item::Signal),
    /// Somebody calls it to talk, or says something that it listens for.
    Call(dialogue::Call),
    /// A power is cast at it.
    CastAt {
        /// Who casts it.
        caster: ObjectId,
        /// Which power: a row of `spells.2da`, or whatever the script says that tells of it.
        power: i32,
        /// Whether it is meant to harm.
        is_harmful: bool,
    },
}

/// How a creature noticed or lost another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Sense {
    /// It sees it now.
    Seen,
    /// It no longer sees it.
    Vanished,
    /// It hears it now.
    Heard,
    /// It no longer hears it.
    Inaudible,
}

/// What an object remembers of the last events it got. `GetEnteringObject`, `GetLastPerceived` and the like read it,
/// also from scripts that another event started later.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Last {
    /// Who came in last. For a door it is who last clicked it or failed to open it.
    pub entering: ObjectId,
    /// Who left last.
    pub exiting: ObjectId,
    /// The number of the last user-defined event.
    pub user_defined: i32,
    /// The creature that it last noticed or lost.
    pub perceived: ObjectId,
    /// How.
    pub sense: Option<Sense>,
    /// The character that has taken a new level last.
    pub levelling: ObjectId,
    /// Who opened it last. For a door it is also who used it last.
    pub opened_by: ObjectId,
    /// Who closed it last.
    pub closed_by: ObjectId,
    /// Who locked it last.
    pub locked_by: ObjectId,
    /// Who unlocked it last.
    pub unlocked_by: ObjectId,
    /// Who used it last.
    pub used_by: ObjectId,
    /// The last change of what is in it.
    pub disturbance: Option<item::Disturbance>,
    /// The closed door that was in its way last.
    pub blocked_by: ObjectId,
    /// Who made it harmless, when it is a mine.
    pub disarmer: ObjectId,
}

impl Events {
    /// Adds an event behind all others that are due at the same time or earlier.
    pub fn post(&mut self, event: Event) {
        let at = self.waiting.partition_point(|other| other.due <= event.due);
        self.waiting.insert(at, event);
    }

    /// Lets an object hear of something at once, which is before the next object has its turn.
    pub fn signal(&mut self, now: Time, caller: ObjectId, target: ObjectId, signal: Signal) {
        self.post(Event { due: now, caller, target, what: What::Signal(signal) });
    }

    /// Whether something is due.
    pub fn is_due(&self, now: Time) -> bool {
        self.waiting.front().is_some_and(|event| event.due <= now)
    }

    /// Takes the next event that is due.
    fn take_due(&mut self, now: Time) -> Option<Event> {
        if self.is_due(now) { self.waiting.pop_front() } else { None }
    }

    /// Forgets everything that waits.
    pub fn clear(&mut self) {
        self.waiting.clear();
    }

    /// The events that wait, in their order.
    pub fn waiting(&self) -> impl ExactSizeIterator<Item = &Event> {
        self.waiting.iter()
    }
}

/// How many events one round may bring. The original has no limit, and two objects that answer each other's events
/// without delay freeze it.
const LIMIT: usize = 100_000;

/// Lets everything happen that is due, also what these events cause without delay (K1 0x004b0b70).
pub(crate) fn deliver_due(ctx: &mut Ctx<'_>) {
    let now = ctx.world.clock.now();
    for _ in 0..LIMIT {
        let Some(event) = ctx.world.events.take_due(now) else { return };
        deliver(ctx, event);
    }
    ke_log::error!("{LIMIT} events in one round, the others wait");
}

fn deliver(ctx: &mut Ctx<'_>, event: Event) {
    let Event { caller, target, what, .. } = event;
    let Some(object) = ctx.world.objects.get(target) else {
        if let What::Run(piece) = what
            && ctx.world.minigame.has_number(target)
        {
            ctx.resume(piece, target);
        }
        return;
    };
    // A creature that is new to the world comes to itself before anything else happens to it (K1 0x004fece0).
    if object.creature().is_some_and(|creature| !creature.routine.spawned) {
        ai::spawn(ctx, target);
    }
    match what {
        What::Run(piece) => ctx.resume(piece, target),
        What::Signal(signal) => hear(ctx, caller, target, signal),
        What::Effect(change) => effect::carry_out(ctx, target, change),
        What::Power(arrival) => power::arrive(ctx, target, arrival),
        What::Destroy => remains::destroy(ctx, target, End::Death),
        What::Vanish => remains::destroy(ctx, target, End::Script),
        What::Open => door::open(ctx, target, caller),
        What::Close => door::close(ctx, target, caller),
    }
}

/// The object remembers what the event says, and runs its script for it.
fn hear(ctx: &mut Ctx<'_>, caller: ObjectId, target: ObjectId, signal: Signal) {
    let Some(object) = ctx.world.objects.get_mut(target) else { return };
    let is_passage = object.door().is_some_and(|door| door.passage.is_some());
    if object.object_type() == ObjectType::Trigger {
        return trigger::hear(ctx, caller, target, signal);
    }
    let last = &mut object.last;
    let hook = match signal {
        Signal::Heartbeat => Hook::Heartbeat,
        Signal::Noticed(creature, sense) => {
            (last.perceived, last.sense) = (creature, Some(sense));
            Hook::Notice
        }
        Signal::UserDefined(number) => {
            last.user_defined = number;
            Hook::UserDefined
        }
        Signal::Enter(creature) => {
            last.entering = creature;
            encounter::start(ctx, target, creature);
            Hook::Enter
        }
        Signal::Exit(creature) => {
            last.exiting = creature;
            Hook::Exit
        }
        Signal::ModuleLoad => Hook::ModuleLoad,
        Signal::PlayerEnter(creature) => {
            last.entering = creature;
            Hook::PlayerEnter
        }
        Signal::Click(creature) => {
            last.entering = creature;
            if is_passage {
                return module::cross(ctx, target, creature);
            }
            Hook::Click
        }
        // The leader opens doors by hand (K1 0x004fece0).
        Signal::Blocked(_) if ctx.world.party.leader() == target => return,
        Signal::Blocked(door) => {
            last.blocked_by = door;
            Hook::Blocked
        }
        Signal::Cross(creature, number) => return module::finish_crossing(ctx, target, creature, number),
        Signal::PlayerLevelUp(creature) => {
            last.levelling = creature;
            Hook::PlayerLevelUp
        }
        Signal::Exhausted => Hook::Exhausted,
        // Only mines hear of that.
        Signal::Disarmed => return,
        Signal::Combat(news) => return combat::hear(ctx, caller, target, news),
        Signal::Touched(touch) => return touch::hear(ctx, caller, target, touch),
        Signal::Charge(charge) => return trap::burst(ctx, caller, target, charge),
        Signal::Item(signal) => return item::hear(ctx, caller, target, signal),
        Signal::Call(call) => return dialogue::hear(ctx, target, call),
        Signal::CastAt { caster, power, is_harmful } => return power::hear(ctx, target, caster, power, is_harmful),
    };
    ctx.run_hook(target, hook);
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::DelayCommand, delay_command);
    table.add(Action::AssignCommand, assign_command);
    table.add(Action::ExecuteScript, execute_script);
    table.add(Action::GetRunScriptVar, |ctx: &mut Ctx<'_>| ctx.world.run_script_variable);
    // Counts from 1 (K2 0x00699ca0).
    table.k2(Action::GetScriptParameter, |ctx: &mut Ctx<'_>, number: i32| {
        let index = usize::try_from(number).ok().and_then(|number| number.checked_sub(1));
        index.and_then(|index| ctx.world.script_parameters.numbers.get(index)).copied().unwrap_or(0)
    });
    table.k2(Action::GetScriptStringParameter, |ctx: &mut Ctx<'_>| ctx.world.script_parameters.text.clone());
    table.add(Action::EventUserDefined, event_user_defined);
    table.add(Action::SignalEvent, signal_event);
    table.add(Action::GetUserDefinedEventNumber, |ctx: &mut Ctx<'_>| last(ctx).user_defined);
    table.add(Action::GetEnteringObject, |ctx: &mut Ctx<'_>| last(ctx).entering);
    // The original has one function for both (K1 0x00537ee0).
    table.add(Action::GetClickingObject, |ctx: &mut Ctx<'_>| last(ctx).entering);
    table.add(Action::GetExitingObject, |ctx: &mut Ctx<'_>| last(ctx).exiting);
    table.add(Action::GetLastPerceived, |ctx: &mut Ctx<'_>| last(ctx).perceived);
    table.add(Action::GetLastPerceptionSeen, |ctx: &mut Ctx<'_>| last(ctx).sense == Some(Sense::Seen));
    table.add(Action::GetLastPerceptionHeard, |ctx: &mut Ctx<'_>| last(ctx).sense == Some(Sense::Heard));
    table.add(Action::GetLastPerceptionVanished, |ctx: &mut Ctx<'_>| last(ctx).sense == Some(Sense::Vanished));
    table.add(Action::GetLastPerceptionInaudible, |ctx: &mut Ctx<'_>| last(ctx).sense == Some(Sense::Inaudible));
}

/// What the object that runs the script remembers. Nothing, when there is none.
fn last(ctx: &Ctx<'_>) -> Last {
    ctx.world.objects.get(ctx.caller()).map(|object| object.last.clone()).unwrap_or_default()
}

/// K1 0x0052fe30. Without an object that runs the script, or when it is gone, the piece is dropped.
fn delay_command(ctx: &mut Ctx<'_>, seconds: f32, piece: Continuation) {
    let caller = ctx.caller();
    if ctx.world.objects.contains(caller) || ctx.world.minigame.has_number(caller) {
        // The original makes a whole number of 64 bits of it and hands on the lower half, so a negative delay lies
        // weeks in the future.
        let millis = (f64::from(seconds) * 1000.0) as i64 as u32;
        let due = ctx.world.clock.now() + u64::from(millis);
        ctx.world.events.post(Event { due, caller, target: caller, what: What::Run(piece) });
    }
}

/// K1 0x0052e720. The piece runs after this script, but before the next object has its turn.
fn assign_command(ctx: &mut Ctx<'_>, target: ObjectId, piece: Continuation) {
    if ctx.world.objects.contains(target) || ctx.world.minigame.has_number(target) {
        let (due, caller) = (ctx.world.clock.now(), ctx.caller());
        ctx.world.events.post(Event { due, caller, target, what: What::Run(piece) });
    }
}

/// K1 0x00535b70. The number stays set after the script, also for scripts that have nothing to do with it.
fn execute_script(ctx: &mut Ctx<'_>, script: Text, object: ObjectId, variable: i32) {
    ctx.world.run_script_variable = variable;
    if let Some(script) = ResRef::from_bytes(script.as_bytes()) {
        ctx.run(script, object);
    }
}

/// The number of a user-defined event among the kinds of events (K1 0x004af630).
const USER_DEFINED: u16 = 11;

fn event_user_defined(_: &mut Ctx<'_>, number: i32) -> ke_script::Event {
    ke_script::Event { kind: USER_DEFINED, ints: vec![number], ..Default::default() }
}

/// K1 0x005439d0. The object hears of it before the next one has its turn.
fn signal_event(ctx: &mut Ctx<'_>, target: ObjectId, event: Arc<ke_script::Event>) {
    let signal = match (event.kind, event.ints.as_slice()) {
        (USER_DEFINED, [number, ..]) => Signal::UserDefined(*number),
        (item::ACTIVATED, _) => match item::activated(&event) {
            Some(signal) => Signal::Item(signal),
            None => return,
        },
        (power::CAST_AT, _) => match power::signal(&event) {
            Some(signal) => signal,
            None => return,
        },
        _ => return,
    };
    if ctx.world.objects.contains(target) {
        ctx.world.events.signal(ctx.world.clock.now(), ctx.caller(), target, signal);
    }
}
