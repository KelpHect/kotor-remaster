//! Whose turn it is: the order in which the objects of the world think and act within a step.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_reflect::Reflect;

use crate::ai;
use crate::ambience;
use crate::effect;
use crate::encounter;
use crate::event;
use crate::movement;
use crate::object::{Hook, ObjectType, lock};
use crate::script::Ctx;
use crate::task;
use crate::trap;

/// How much the game cares about an object. Higher ones have their turns first in every step (K1 0x004b0b70).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Reflect)]
#[reflect(name = "TurnLevel")]
pub enum Level {
    /// Nobody of the party is in the area.
    #[default]
    Idle,
    /// The party is in the area.
    Awake,
    /// It fights, or it was in the party before.
    Alert,
    /// It belongs to the party.
    Party,
}

/// The objects that have turns, by level.
///
/// The order is that in which objects came to their level, and each level remembers whose turn was last. When an object
/// causes something that happens at once, its level stops there and goes on with the next object in the next step.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Turns {
    levels: [Round; 4],
}

#[derive(Clone, Debug, Default, PartialEq, Reflect)]
struct Round {
    members: Vec<ObjectId>,
    /// The position of the one whose turn was last.
    last: u32,
}

impl Level {
    /// All levels, the first one to have its turns first.
    const FIRST_TO_LAST: [Self; 4] = [Self::Party, Self::Alert, Self::Awake, Self::Idle];
}

impl Turns {
    /// Gives an object turns on this level, and only there.
    pub fn set(&mut self, id: ObjectId, level: Level) {
        if self.level(id) == Some(level) {
            return;
        }
        self.remove(id);
        self.levels[level as usize].members.push(id);
    }

    /// Takes an object's turns away.
    pub fn remove(&mut self, id: ObjectId) {
        for round in &mut self.levels {
            round.members.retain(|member| *member != id);
        }
    }

    /// Keeps the turns only of objects for which `keep` holds.
    pub fn retain(&mut self, keep: impl Fn(ObjectId) -> bool) {
        for round in &mut self.levels {
            round.members.retain(|member| keep(*member));
        }
    }

    /// The level of an object that has turns.
    pub fn level(&self, id: ObjectId) -> Option<Level> {
        let round = self.levels.iter().position(|round| round.members.contains(&id))?;
        Level::FIRST_TO_LAST.into_iter().find(|level| *level as usize == round)
    }

    /// Goes on to the next object of a level.
    fn next(&mut self, level: Level) -> Option<ObjectId> {
        let round = &mut self.levels[level as usize];
        round.last += 1;
        if round.last as usize >= round.members.len() {
            round.last = 0;
        }
        round.members.get(round.last as usize).copied()
    }

    /// The objects of a level, in the order of their turns.
    pub(crate) fn members(&self, level: Level) -> &[ObjectId] {
        &self.levels[level as usize].members
    }
}

/// Lets due events happen and gives every object its turn, as far as events don't interrupt a level (K1 0x004b0b70).
///
/// The original also stops a level when it has used up its share of ten milliseconds of real time. A result must not
/// depend on the speed of the computer, so that rule is left out.
pub(crate) fn run(ctx: &mut Ctx<'_>) {
    for level in Level::FIRST_TO_LAST {
        movement::advance(ctx, level);
        let mut first = None;
        let members = ctx.world.turns.members(level).len();
        for taken in 0..=members {
            event::deliver_due(ctx);
            // The round ends when it comes back to its first object. That one counts as the last to have had a turn, so
            // the next step starts one place further on. It can also have left the level, so the number of turns is a
            // limit too.
            let Some(id) = ctx.world.turns.next(level) else { break };
            if first == Some(id) || taken == members {
                break;
            }
            first.get_or_insert(id);
            take_turn(ctx, id);
            if ctx.world.events.is_due(ctx.world.clock.now()) {
                break;
            }
        }
    }
}

fn take_turn(ctx: &mut Ctx<'_>, id: ObjectId) {
    match ctx.world.objects.get(id).map(|object| object.object_type()) {
        Some(ObjectType::Creature) => ai::take_turn(ctx, id),
        // Doors and placeables (K1 0x005889c0, 0x005849d0) pass over the first heartbeat and note its time. Placeables of
        // K2 have it at once in the first six seconds of a day (0x005f4c00), as in a new module after a game was loaded.
        Some(kind @ (ObjectType::Door | ObjectType::Placeable)) => {
            let is_early = kind == ObjectType::Placeable && ctx.content.game() == Game::K2;
            beat(ctx, id, if is_early { First::Early } else { First::Skipped });
            effect::update(ctx, id);
            task::work(ctx, id);
        }
        // Areas of effect do the same, but no effects work on them (K1 0x00595d10).
        Some(ObjectType::AreaOfEffect) => {
            beat(ctx, id, First::Skipped);
            task::work(ctx, id);
        }
        Some(ObjectType::Encounter) => encounter::take_turn(ctx, id),
        // Triggers don't (K1 0x0058d760).
        Some(ObjectType::Trigger) => {
            beat(ctx, id, First::Kept);
            trap::show(ctx, id);
            task::work(ctx, id);
        }
        _ => {}
    }
}

/// Whether the first heartbeat of an object runs its script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum First {
    /// It does.
    Kept,
    /// It only starts the clock.
    Skipped,
    /// It only starts the clock, but in the first six seconds of a day there is another one before it.
    Early,
}

/// Runs the heartbeat script of an object that isn't a creature, every six seconds. Gives back whether it was time for it.
pub(crate) fn beat(ctx: &mut Ctx<'_>, id: ObjectId, first: First) -> bool {
    const INTERVAL: u64 = 6000;
    let (now, today) = (ctx.world.clock.now(), ctx.world.clock.today());
    let Some(object) = ctx.world.objects.get_mut(id) else { return false };
    let is_early = now.since(object.heartbeat.unwrap_or(today)) < INTERVAL;
    if is_early && !(first == First::Early && object.heartbeat.is_none()) {
        return false;
    }
    // After an early one the next one is counted from midnight.
    let before = object.heartbeat.replace(if is_early { today + 1 } else { now });
    if (is_early || before.is_some() || first == First::Kept) && !ctx.world.is_dead(id) {
        if ctx.content.game() == Game::K2 {
            lock::grow(ctx.world, id);
        }
        ctx.run_hook(id, Hook::Heartbeat);
    }
    true
}

/// Gives the module and the area their turns, one in every other step each (K1 0x004c6dc0).
pub(crate) fn run_module(ctx: &mut Ctx<'_>) {
    let (module, area) = (ctx.world.module.object, ctx.world.area.object);
    if ctx.world.clock.step().is_multiple_of(2) {
        // It doesn't look at the clock when its script has run (K1 0x004c6c90).
        if !beat(ctx, module, First::Skipped) {
            ambience::pass_time(ctx);
        }
    } else {
        ambience::fall(ctx);
        ambience::thunder(ctx);
        beat(ctx, area, First::Skipped);
    }
}
