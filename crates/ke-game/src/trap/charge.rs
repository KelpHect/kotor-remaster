//! K2: blowing locked doors and boxes open with a mine.

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::Skill;

use super::work::{self, New};
use super::{Farewell, GOES_OFF, trap_mut};
use crate::area::{self, Arrival};
use crate::event::{Event, Signal, What};
use crate::messages;
use crate::object::{Object, ObjectType, by_rules, touch::Touch};
use crate::script::Ctx;
use crate::world::World;

/// What a door or a box hears of a mine that somebody has put on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Charge {
    /// It goes off. The number says how strong it is.
    GoesOff(i32),
    /// The lock is broken, and the door opens.
    Opens,
}

/// How strong a kind of mine is against locks, or nothing when it can't open any (K2 0x0087c590, 0x005b5ad0).
pub(crate) fn strength(kind: u8) -> Option<i32> {
    match kind {
        3 | 6 | 14 => Some(0),
        4 | 7 | 15 => Some(3),
        5 | 8 | 16 | 19 | 21 | 25 => Some(9),
        20 | 22 | 26 => Some(12),
        _ => None,
    }
}

/// The mine that somebody has put on a door or a box.
fn charge_on(world: &World, thing: ObjectId) -> Option<ObjectId> {
    let mines = world.objects.of_type(ObjectType::Trigger);
    mines.filter(|mine| mine.trap().is_some_and(|trap| trap.hangs_on == thing)).map(Object::id).next()
}

/// Puts a mine on a locked door or box. It goes off three seconds later. Nobody steps on it, and a second one does nothing.
/// `total` is how well its maker has done it.
pub(crate) fn put_on(ctx: &mut Ctx<'_>, thing: ObjectId, kind: u8, by: ObjectId, total: i32) {
    const FUSE: u64 = 3000;
    let Some(place) = ctx.world.objects.get(thing).map(Object::position) else { return };
    let Some(faction) = ctx.world.objects.get(by).map(|maker| maker.faction) else { return };
    if charge_on(ctx.world, thing).is_some() {
        return;
    }
    let new = New { kind, creator: by, place, difficulties: [total; 2], faction };
    let mut mine = work::make(ctx.world, ctx.content, &new);
    if let Some(trap) = mine.trigger_mut().and_then(|trigger| trigger.trap.as_deref_mut()) {
        (trap.hangs_on, trap.is_detectable, trap.is_disarmable) = (thing, false, false);
    }
    let mine = ctx.world.add(mine);
    area::enter(ctx.world, mine, Arrival::Quiet);
    let what = What::Signal(Signal::Charge(Charge::GoesOff(strength(kind).unwrap_or(0))));
    let due = ctx.world.clock.now() + FUSE;
    ctx.world.events.post(Event { due, caller: by, target: thing, what });
}

/// A door or a box hears of the mine on it. The lock gives way when the mine is strong enough for it. A door opens a second
/// later, a box is only unlocked (K2 0x00617b40, 0x005f2fe0).
pub(crate) fn burst(ctx: &mut Ctx<'_>, by: ObjectId, thing: ObjectId, charge: Charge) {
    const DELAY: u64 = 1000;
    let now = ctx.world.clock.now();
    let Some(object) = ctx.world.objects.get(thing) else { return };
    let (is_door, Some(lock)) = (object.door().is_some(), object.lock()) else { return };
    let strength = match charge {
        Charge::GoesOff(strength) => strength,
        Charge::Opens => {
            unlock(ctx.world, thing);
            return crate::door::open(ctx, thing, thing);
        }
    };
    let Some(mine) = charge_on(ctx.world, thing) else { return };
    let needed = i32::from(lock.difficulty(ctx.world, ctx.content));
    let rank = by_rules(ctx.world, ctx.content, by, |creature| creature.skill(Skill::Demolitions, None)).unwrap_or(0);
    // The original divides by twenty for boxes, so that only the best get something for their skill.
    let total = 20 + strength + rank / if is_door { 2 } else { 20 };
    let gives_way = total >= needed;
    if gives_way {
        if is_door {
            let what = What::Signal(Signal::Charge(Charge::Opens));
            ctx.world.events.post(Event { due: now + DELAY, caller: by, target: thing, what });
        } else {
            unlock(ctx.world, thing);
        }
        ctx.world.events.signal(now, by, thing, Signal::Touched(Touch::Unlocked));
    }
    if is_door {
        tell(ctx, gives_way, [total, 20, rank, strength, needed]);
    } else {
        messages::tell(ctx.world, ctx.content, by, GOES_OFF, &[]);
    }
    if let Some(trap) = trap_mut(ctx.world, mine) {
        trap.farewell = Farewell::Burst;
    }
    area::destroy_later(ctx.world, mine, 0);
}

fn unlock(world: &mut World, thing: ObjectId) {
    let object = world.objects.get_mut(thing);
    if let Some(lock) = object.and_then(Object::lock_mut) {
        lock.locked = false;
    }
}

/// Tells the player whether his mine has opened a door.
fn tell(ctx: &mut Ctx<'_>, gives_way: bool, numbers: [i32; 5]) {
    const LINE: u32 = 128_535;
    const OPENS: u32 = 128_534;
    const HOLDS: u32 = 128_533;
    let result = messages::fill(ctx.world, ctx.content, if gives_way { OPENS } else { HOLDS }, &[]);
    let [total, roll, rank, strength, needed] = numbers.map(|number| number.to_string());
    let tokens = ["", &result, &total, &roll, &rank, &strength, &needed];
    let line = messages::fill(ctx.world, ctx.content, LINE, &tokens);
    ctx.world.messages.add(line);
}
