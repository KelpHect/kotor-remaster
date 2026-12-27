//! When creatures think, and what they notice.

pub(crate) mod handlers;
mod senses;
pub(crate) mod unseen;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_reflect::Reflect;

pub(crate) use senses::reach;
pub use senses::{Noticed, Senses};
pub use unseen::Reward;

use crate::clock::Time;
use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::item;
use crate::object::{Hook, Objects, creature};
use crate::random::Random;
use crate::script::Ctx;
use crate::task;
use crate::trap;
use crate::turn::Level;
use crate::world::World;
use senses::Look;

/// When a creature thinks and looks around.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Routine {
    /// Whether its spawn script has run.
    pub spawned: bool,
    /// What it notices.
    pub senses: Senses,
    /// When its heartbeat script ran last, or when it had its first turn.
    beat: Option<Time>,
    /// How long after that the next one is due, in milliseconds.
    interval: u32,
    /// How many turns it has had since then. Counts only while nobody of the party is in the area.
    turns: i32,
    /// When it last looked around.
    looked: Option<Time>,
    /// How many turns it has had since then, less a random number. Counts like `turns`.
    turns_since_look: i32,
    /// K2: the level of its turns before a script chose another one.
    level_before: Level,
}

/// A script of K2 chooses how often a creature has its turns (K2 0x0066b640).
fn set_level(ctx: &mut Ctx<'_>, id: ObjectId, level: i32) {
    let level = match level {
        0 => Level::Idle,
        1 => Level::Awake,
        2 => Level::Alert,
        _ => Level::Party,
    };
    let before = ctx.world.turns.level(id).unwrap_or_default();
    if let Some(routine) = routine_of(&mut ctx.world.objects, id) {
        routine.level_before = before;
        ctx.world.turns.set(id, level);
    }
}

/// A creature has its turns as often as before a script chose something else (K2 0x0066b800).
fn reset_level(ctx: &mut Ctx<'_>, id: ObjectId) {
    if let Some(routine) = routine_of(&mut ctx.world.objects, id) {
        let level = routine.level_before;
        ctx.world.turns.set(id, level);
    }
}

impl Routine {
    /// The routine of a new creature. A spread at the start keeps creatures from thinking all at once
    /// (K1 0x004f7a10).
    pub fn new(random: &mut Random) -> Self {
        let interval = next_interval(random);
        Self { interval, turns: random.below(100), turns_since_look: random.below(100), ..Self::default() }
    }

    /// Lets the next heartbeat come at once, because something has changed what the creature does (K1 0x004da330).
    pub(crate) fn think_soon(&mut self) {
        self.beat = Some(Time::from_millis(1));
    }
}

/// Runs the heartbeat script of a creature now. The next one is due as long after that as it would have been after the
/// last (K2 0x00679810).
fn force_heartbeat(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.objects.get(id).is_some_and(|object| object.creature().is_some()) {
        ctx.run_hook(id, Hook::Heartbeat);
        let now = ctx.world.clock.now();
        if let Some(routine) = routine_of(&mut ctx.world.objects, id) {
            routine.beat = Some(now);
        }
    }
}

/// Three seconds and a random part of 1.2 more (K1 0x004eb6e0).
fn next_interval(random: &mut Random) -> u32 {
    3000 + random.below(1200) as u32
}

/// Why a creature thinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Occasion {
    /// It is its turn.
    Turn,
    /// Something happened to it before it ever had a turn.
    Event,
}

/// A creature's turn: it thinks and works on its tasks.
///
/// The original goes through this list (K1 0x004fe210, K2 0x00569320), and what isn't here yet belongs in the same place:
/// its level; spawn, heartbeat and looks; the timers of its combat round and of its excitement; its effects; its tasks; its height above the ground; its state of mind; mines nearby; the timers that end a fight; what
/// a member of the party regains; its level again, when a fight began or ended.
pub(crate) fn take_turn(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.party.contains(id) {
        ctx.world.turns.set(id, Level::Party);
    }
    think(ctx, id, Occasion::Turn);
    let elapsed = combat::tick(ctx, id);
    effect::update(ctx, id);
    item::restore(ctx, id);
    task::work(ctx, id);
    trap::look_out(ctx, id);
    combat::calm_down(ctx, id, elapsed);
    effect::recover(ctx, id, elapsed);
    unseen::pass_time(ctx.world, id, elapsed.max(0) as u64);
}

/// Brings a new creature to life before the first event reaches it.
pub(crate) fn spawn(ctx: &mut Ctx<'_>, id: ObjectId) {
    think(ctx, id, Occasion::Event);
}

/// Lets a creature notice everybody around it at once, as the player's character does on arrival (K1 0x004b3d10).
pub(crate) fn look_around(world: &mut World, content: &Content, id: ObjectId) {
    senses::look(world, content, id, Look::Everybody);
}

/// Lets a creature forget whom it has noticed and look around again, so that it hears of everybody once more.
pub(crate) fn look_anew(world: &mut World, content: &Content, id: ObjectId) {
    if let Some(routine) = routine_of(&mut world.objects, id) {
        routine.senses.forget(|_| true);
        look_around(world, content, id);
    }
}

/// Runs the spawn script and, when they are due, the heartbeat script and the looks around (K1 0x004eb6e0, K2 0x0056b8a0).
fn think(ctx: &mut Ctx<'_>, id: ObjectId, occasion: Occasion) {
    let now = ctx.world.clock.now();
    let in_party = ctx.world.party.contains(id);
    let Some(creature) = ctx.world.objects.get(id).and_then(|object| object.creature()) else { return };
    let mut spawned = creature.routine.spawned;
    let from_encounter = creature.encounter.is_valid();
    if !spawned {
        creature::grow(ctx.world, ctx.content, id);
        ctx.run_hook(id, Hook::Spawn);
        // Everything else happens at once, too, for members of the party, for creatures of encounters, and in K2 for all
        // (K2 0x0056b8a0). The others of K1 only start their clocks.
        spawned = ctx.content.game() == Game::K1 && !from_encounter && !in_party;
    }
    let active = ctx.world.turns.level(id) > Some(Level::Idle);
    // Without a last time it counts from midnight, so everything comes later in a module whose time begins with the visit.
    let today = ctx.world.clock.today();
    let due = |last: Option<Time>, interval: u32| {
        !spawned || occasion == Occasion::Turn && now.since(last.unwrap_or(today)) >= u64::from(interval)
    };

    let Some(routine) = routine_of(&mut ctx.world.objects, id) else { return };
    if due(routine.beat, routine.interval) {
        routine.turns += 1;
        if active || !spawned || routine.turns >= (routine.interval >> 6) as i32 {
            // The first time in an ordinary creature's life only starts the clock.
            let beats = !spawned || routine.beat.is_some();
            routine.turns = 0;
            routine.beat = Some(now);
            if beats && !ctx.world.is_dead(id) {
                ctx.run_hook(id, Hook::Heartbeat);
                effect::run_state_script(ctx, id);
            }
            let interval = next_interval(&mut ctx.world.random.turns);
            let Some(routine) = routine_of(&mut ctx.world.objects, id) else { return };
            routine.interval = interval;
        }
    }

    // The original has an interval for this look too, but never notes its time, so it is due whenever the day is older than
    // that: four seconds, or less than one in a fight.
    let is_alert = ctx.world.objects.get(id).and_then(|it| it.creature()).is_some_and(|it| it.combat.is_alert());
    if !spawned || !in_party && (is_alert && occasion == Occasion::Turn || due(None, 4000)) {
        senses::look(ctx.world, ctx.content, id, Look::Party);
    }

    let interval = if ctx.world.party.player == id { 200 } else { 4000 };
    let Some(routine) = routine_of(&mut ctx.world.objects, id) else { return };
    if due(routine.looked, interval) {
        routine.turns_since_look += 1;
        if active || !spawned || routine.turns_since_look >= 150 {
            let looks = !spawned || routine.looked.is_some();
            routine.looked = Some(now);
            routine.turns_since_look = ctx.world.random.turns.below(50);
            if looks {
                senses::look(ctx.world, ctx.content, id, if in_party { Look::Everybody } else { Look::Others });
            }
            if !ctx.world.area.occupied && active {
                ctx.world.turns.set(id, Level::Idle);
            }
        }
    }
    if let Some(routine) = routine_of(&mut ctx.world.objects, id) {
        routine.spawned = true;
    }
}

fn routine_of(objects: &mut Objects, id: ObjectId) -> Option<&mut Routine> {
    Some(&mut objects.get_mut(id)?.creature_mut()?.routine)
}
