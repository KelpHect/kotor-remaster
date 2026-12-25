//! What goes on in the world, in the form of the original's saves: variables and events.

use std::sync::Arc;

use ke_formats::gff::{Struct, Value};
use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_rules::PowerId;
use ke_script::{Continuation, Effect};

use super::numbers::{Numbers, change_effect, change_script};
use super::write::list_of;
use crate::clock::Clock;
use crate::content::Content;
use crate::effect::Change;
use crate::event::{Event, Sense, Signal, What};
use crate::object::Locals;
use crate::power::{Arrival, Cast};
use crate::world::World;

/// The variables that scripts keep on an object, the area or the module (K1 0x0059b250, K2 0x005e9510).
pub(super) fn read_variables(from: &Struct) -> Locals {
    let list = |label: &str| from.structure("SWVarTable").map(|table| table.list(label)).unwrap_or_default().iter();
    Locals::from_parts(
        list("BitArray").map(|word| word.u32("Variable").unwrap_or_default()),
        list("ByteArray").map(|number| number.u8("Variable").unwrap_or_default()),
    )
}

/// The struct that [`read_variables`] reads.
pub(super) fn write_variables(locals: &Locals, game: Game) -> Struct {
    let (switches, numbers) = locals.parts(game);
    let mut table = Struct::new(0);
    table.set("BitArray", Value::List(list_of(0, "Variable", switches, |word| Value::U32(*word))));
    table.set("ByteArray", Value::List(list_of(0, "Variable", numbers, |number| Value::U8(*number))));
    table
}

/// The kinds of events (K1 0x004afea0).
mod event {
    pub(super) const RUN: u32 = 1;
    pub(super) const APPLY_EFFECT: u32 = 5;
    pub(super) const POWER: u32 = 8;
    pub(super) const SIGNAL: u32 = 10;
    pub(super) const DESTROY: u32 = 11;
    pub(super) const REMOVE_EFFECT: u32 = 14;
}

/// What an object can hear of, as scripts and the original number it (K1 0x004fece0, 0x0050d6c0).
mod signal {
    pub(super) const HEARTBEAT: u16 = 0;
    pub(super) const NOTICED: u16 = 1;
    pub(super) const CAST_AT: u16 = 2;
    pub(super) const USER_DEFINED: u16 = 11;
    pub(super) const ENTER: u16 = 12;
    pub(super) const EXIT: u16 = 13;
    pub(super) const PLAYER_ENTER: u16 = 14;
    pub(super) const MODULE_LOAD: u16 = 17;
    pub(super) const EXHAUSTED: u16 = 21;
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
            Some(event::RUN) => {
                let piece = Continuation::from_save(data?, |name| content.script(name).cloned())?;
                What::Run(change_script(piece, &|id| numbers.find(id)))
            }
            Some(event::SIGNAL) => What::Signal(read_signal(&ke_script::Event::from_save(data?), caller, numbers)?),
            Some(event::APPLY_EFFECT) => What::Effect(Change::Apply(Arc::new(read_effect(data?, numbers)))),
            Some(event::REMOVE_EFFECT) => What::Effect(Change::Remove(Effect::from_save(data?).id)),
            Some(event::DESTROY) => What::Destroy,
            Some(event::POWER) => What::Power(read_arrival(data?, numbers)?),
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

/// A power that is on its way (K1 0x004ee2e0).
fn read_arrival(from: &Struct, numbers: &Numbers) -> Option<Arrival> {
    let object = |label| numbers.find(from.u32(label).map_or(ObjectId::INVALID, ObjectId::new));
    let place = ["TargetPosX", "TargetPosY", "TargetPosZ"].map(|label| from.f32(label).unwrap_or_default());
    let cast = Cast {
        power: PowerId(u16::try_from(from.i32("SpellId")?).ok()?),
        target: object("TargetId"),
        place: place.into(),
        item: object("ItemId"),
    };
    let script = ResRef::from_bytes(from.string("Script")?).unwrap_or_default();
    Some(Arrival { cast, script, cost: 0 })
}

/// The struct that [`read_arrival`] reads (K1 0x004ee230).
fn write_arrival(world: &World, caster: ObjectId, arrival: &Arrival, numbers: &Numbers) -> Struct {
    let Arrival { cast: Cast { power, target, place, item }, script, .. } = arrival;
    let object = |id: ObjectId| Value::U32(numbers.in_file(id).raw());
    let mut data = Struct::new(26_214);
    data.set("SpellId", Value::I32(power.0.into()));
    data.set("CasterId", object(caster));
    data.set("TargetId", object(*target));
    data.set("AreaId", object(world.area.object));
    data.set("ItemId", object(*item));
    data.set("Script", Value::String(script.as_str().into()));
    for (label, value) in ["TargetPosX", "TargetPosY", "TargetPosZ"].into_iter().zip(place.to_array()) {
        data.set(label, Value::F32(value));
    }
    data
}

/// An effect with the numbers that objects have here.
pub(super) fn read_effect(from: &Struct, numbers: &Numbers) -> Effect {
    let mut effect = Effect::from_save(from);
    change_effect(&mut effect, &|id| numbers.find(id));
    effect
}

/// The struct that [`read_effect`] reads.
pub(super) fn write_effect(effect: &Effect, numbers: &Numbers) -> Struct {
    let mut effect = effect.clone();
    change_effect(&mut effect, &|id| numbers.in_file(id));
    effect.to_save()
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
        signal::EXHAUSTED => Signal::Exhausted,
        signal::CAST_AT => {
            let is_harmful = from.ints.get(1).is_some_and(|number| *number != 0);
            Signal::CastAt { caster: object().unwrap_or_default(), power: int?, is_harmful }
        }
        _ => return None,
    })
}

/// The events of a world in the form in which [`read_events`] reads them. What the original has no event for is left out:
/// nearly all of it happens within the same step.
pub(super) fn write_events(world: &World, numbers: &Numbers) -> Vec<Struct> {
    let number = |id: ObjectId| Value::U32(numbers.in_file(id).raw());
    let entry = |event: &Event| {
        let (id, data) = match &event.what {
            What::Run(piece) => {
                let piece = change_script(piece.clone(), &|id| numbers.in_file(id)).to_save();
                (event::RUN, Some(Struct { id: 30_583, ..piece }))
            }
            What::Signal(signal) => {
                let heard = write_signal(world, signal, numbers)?;
                (event::SIGNAL, Some(Struct { id: 17_476, ..heard.to_save() }))
            }
            What::Effect(Change::Apply(effect)) => {
                let data = write_effect(effect, numbers);
                (event::APPLY_EFFECT, Some(Struct { id: 4369, ..data }))
            }
            What::Effect(Change::Remove(name)) => {
                let data = Effect::new(*name, 0).to_save();
                (event::REMOVE_EFFECT, Some(Struct { id: 4369, ..data }))
            }
            What::Power(arrival) => (event::POWER, Some(write_arrival(world, event.target, arrival, numbers))),
            What::Destroy | What::Vanish => (event::DESTROY, None),
            What::Open | What::Close => return None,
        };
        let [day, time] = world.clock.day_and_time(event.due);
        let mut entry = Struct::new(43_981);
        entry.set("Day", Value::U32(day));
        entry.set("Time", Value::U32(time));
        entry.set("ObjectId", number(event.target));
        entry.set("CallerId", number(event.caller));
        entry.set("EventId", Value::U32(id));
        if let Some(data) = data {
            entry.set("EventData", Value::Struct(data));
        }
        Some(entry)
    };
    world.events.waiting().filter_map(entry).collect()
}

/// A signal as an event of scripts.
fn write_signal(world: &World, signal: &Signal, numbers: &Numbers) -> Option<ke_script::Event> {
    let (kind, ints, objects) = match signal {
        Signal::Heartbeat => (signal::HEARTBEAT, vec![], vec![]),
        Signal::Noticed(creature, sense) => {
            let sense = SENSES.iter().position(|other| other == sense)?;
            (signal::NOTICED, vec![sense as i32], vec![*creature])
        }
        Signal::UserDefined(number) => (signal::USER_DEFINED, vec![*number], vec![]),
        Signal::Enter(_) => (signal::ENTER, vec![world.campaign.is_loaded.into()], vec![]),
        Signal::Exit(_) => (signal::EXIT, vec![], vec![]),
        Signal::ModuleLoad => (signal::MODULE_LOAD, vec![], vec![]),
        Signal::PlayerEnter(player) => (signal::PLAYER_ENTER, vec![], vec![*player]),
        Signal::Exhausted => (signal::EXHAUSTED, vec![], vec![]),
        Signal::CastAt { caster, power, is_harmful } => {
            (signal::CAST_AT, vec![*power, (*is_harmful).into()], vec![*caster])
        }
        _ => return None,
    };
    let objects = objects.into_iter().map(|object| numbers.in_file(object)).collect();
    Some(ke_script::Event { kind, ints, objects, ..Default::default() })
}
