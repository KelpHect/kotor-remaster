//! Force powers, and everything that works like one: what items and some creatures can do.
//!
//! | File | What is there |
//! |---|---|
//! | `cast.rs` | the task of casting: going near enough, preparing, paying, letting go |
//! | `look.rs` | what is seen and heard when a power goes |
//! | `menu.rs` | what the display offers of them, and what the player orders |
//! | `talent.rs` | what a creature can do now, and which of it scripts choose in a fight |
//! | `shape.rs` | the objects inside a ball, a cone and the like |
//! | `handlers.rs` | what scripts ask and order |
//!
//! [`release`] lets a power go. When it arrives, the script of its row in `spells.2da` runs on the caster, and that script
//! makes the effects and lets the target hear of it. Items that work like a power come in here as well.

mod cast;
mod handlers;
mod look;
mod menu;
mod shape;
mod talent;

use ke_formats::ResRef;
use ke_formats::objects::SpecialAbility;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{FlightPath, PowerId, Price};

pub use cast::{Casting, Order, Stage, approach, order};

pub(crate) use cast::work;
pub(crate) use handlers::{CAST_AT, register, signal};
pub(crate) use menu::{command, forms, hostile, implant, is_free, own, switch_implant};

use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::event::{Event, What};
use crate::object::{Hook, Object, ObjectType, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// What somebody casts, and at what.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "PowerCast")]
pub struct Cast {
    /// The row in `spells.2da`.
    pub power: PowerId,
    /// On whom. No object when it is only meant for a place.
    pub target: ObjectId,
    /// Where.
    pub place: Vec3,
    /// The item that does it, if it isn't the caster himself.
    pub item: ObjectId,
}

/// A power that is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "PowerArrival")]
pub struct Arrival {
    /// What was cast.
    pub cast: Cast,
    /// The script that does what the power does.
    pub script: ResRef,
    /// The Force points that it cost.
    pub cost: i32,
}

/// By what means somebody casts a power. That decides what it costs and on which level it counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "PowerMeans")]
pub enum Means {
    /// With Force points, as a member of one of his classes: the place of the class among them.
    Force(u8),
    /// As an ability of his own. It costs nothing.
    Ability,
    /// For nothing: a script wants it so, or a thing casts it.
    #[default]
    Free,
}

/// An ability of a creature's own, such as the fury of Wookiees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PowerAbility")]
pub struct Ability {
    /// The row in `spells.2da`.
    pub power: PowerId,
    /// Whether it can be used. Nothing in the games uses one up.
    pub is_ready: bool,
    /// The level on which it counts.
    pub level: u8,
}

impl Ability {
    pub(crate) fn read(from: &SpecialAbility) -> Self {
        Self { power: PowerId(from.spell), is_ready: from.flags & 1 != 0, level: from.caster_level }
    }
}

/// What an object remembers of powers: of those that it casts, and of the last one that was cast at it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "PowerMemory")]
pub struct Memory {
    /// What it cast last.
    pub last: Option<Cast>,
    /// By what means.
    pub means: Means,
    /// Whether an item does it. This is over as soon as the power has arrived.
    pub is_by_item: bool,
    /// The Force points that it cost.
    pub cost: i32,
    /// The power whose script runs on it right now. The effects that this script makes belong to the power.
    pub running: Option<PowerId>,
    /// The last power that was cast at it.
    pub heard: Option<Heard>,
    /// K2: the form that a creature has taken on, a row in `spells.2da`.
    pub form: Option<PowerId>,
}

/// What an object hears of a power that is cast at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PowerHeard")]
pub struct Heard {
    /// Who casts it. An area of effect counts as whoever made it.
    pub caster: ObjectId,
    /// Which one. The script that tells of it says so, and it can say anything.
    pub power: i32,
    /// Whether it is meant to harm.
    pub is_harmful: bool,
}

/// Whether a creature has the ability to do this, and can use it now (K1 0x005a68e0).
fn has_ability(world: &World, id: ObjectId, power: PowerId) -> bool {
    let creature = world.objects.get(id).and_then(Object::creature);
    creature.is_some_and(|creature| creature.abilities.iter().any(|it| it.power == power && it.is_ready))
}

/// Whether a creature has the Force points for a power now, whether it knows it or not (K1 0x005a5550).
pub(crate) fn can_afford(world: &World, content: &Content, id: ObjectId, power: PowerId) -> bool {
    let Some(object) = world.objects.get(id) else { return false };
    let points = object.creature().map(|creature| (creature.all_force_points(), object.all_hit_points()));
    let Some((power, (force, hits))) = content.rules().and_then(|rules| rules.power(power)).zip(points) else {
        return false;
    };
    by_rules(world, content, id, |it| it.can_pay(power, force, hits)).unwrap_or(false)
}

/// Takes the points for a power, first those that effects have lent, and says how many Force points that were. Whoever has
/// too few has none afterwards (K1 0x005a55c0, K2 0x006b91b0).
fn pay(ctx: &mut Ctx<'_>, id: ObjectId, power: PowerId) -> i32 {
    let power = ctx.content.rules().and_then(|rules| rules.power(power));
    let price = power.and_then(|power| by_rules(ctx.world, ctx.content, id, |it| it.price(power)));
    let Some(Price { force_points, hit_points }) = price else { return 0 };
    let Some(object) = ctx.world.objects.get_mut(id) else { return 0 };
    if let Some(creature) = object.creature_mut() {
        let missing = take(&mut creature.condition.lent_force_points, force_points);
        creature.force_points = (creature.force_points - missing).max(0);
        let missing = take(&mut creature.condition.lent_hit_points, hit_points);
        object.hit_points -= missing.min(object.hit_points.max(0));
    }
    force_points
}

/// Takes points from those that are lent, and says how many are missing then.
fn take(lent: &mut i32, points: i32) -> i32 {
    let missing = points - *lent;
    *lent = (-missing).max(0);
    missing.max(0)
}

/// On which level somebody casts what he casts (K1 0x00536ad0).
pub(crate) fn caster_level(world: &World, content: &Content, id: ObjectId) -> i32 {
    let Some(object) = world.objects.get(id) else { return 0 };
    let memory = &object.powers;
    let by_itself = || {
        let power = content.rules()?.power(memory.last?.power)?;
        Some((2 * i32::from(power.innate_level) - 1).max(10))
    };
    let Some(creature) = object.creature() else {
        return object.placeable().and_then(|_| by_itself()).unwrap_or(0);
    };
    match memory.means {
        _ if memory.is_by_item => item_level(world, id),
        Means::Free => by_itself().unwrap_or(0),
        Means::Force(place) => {
            let class = creature.sheet.classes.get(usize::from(place));
            class.map_or(0, |class| class.level.saturating_sub(class.drained).into())
        }
        Means::Ability => {
            let ability = creature.abilities.iter().find(|it| memory.last.is_some_and(|last| last.power == it.power));
            ability.map_or(u8::MAX, |ability| ability.level).into()
        }
    }
}

/// On which level somebody uses an item: that of the class he has learned last (K1 0x0050f170).
fn item_level(world: &World, id: ObjectId) -> i32 {
    let creature = world.objects.get(id).and_then(Object::creature);
    creature.and_then(|creature| creature.sheet.classes.last()).map_or(0, |class| class.level.into())
}

/// Lets a power go that costs nothing. What flies is on its way now, and when it arrives, the script of the power runs on
/// the caster (K1 0x004cdf50).
pub fn release(ctx: &mut Ctx<'_>, caster: ObjectId, cast: &Cast) {
    let Some(object) = ctx.world.objects.get_mut(caster) else { return };
    object.powers.last = Some(*cast);
    object.powers.is_by_item = cast.item.is_valid();
    send(ctx, caster, cast, None, 0);
}

/// Lets it arrive after the time of its flight.
fn send(ctx: &mut Ctx<'_>, caster: ObjectId, cast: &Cast, path: Option<FlightPath>, cost: i32) {
    let millis = flight_time(ctx, caster, cast, path);
    look::show(ctx, caster, cast, path, millis);
    let due = ctx.world.clock.now() + u64::from(millis);
    let power = ctx.content.rules().and_then(|rules| rules.power(cast.power));
    let script = power.map_or(ResRef::default(), |power| power.impact_script);
    let arrival = Arrival { cast: *cast, script, cost };
    ctx.world.events.post(Event { due, caller: caster, target: caster, what: What::Power(arrival) });
}

/// How long a power is on its way, in milliseconds (K1 0x004cb9e0).
fn flight_time(ctx: &Ctx<'_>, caster: ObjectId, cast: &Cast, path: Option<FlightPath>) -> u32 {
    let power = ctx.content.rules().and_then(|rules| rules.power(cast.power));
    let place = |id| ctx.world.objects.get(id).map(Object::position);
    let to = if cast.target.is_valid() { place(cast.target) } else { Some(cast.place) };
    let distance = place(caster).zip(to).map_or(0.0, |(from, to)| from.distance(to));
    power.map_or(0, |power| power.flight_time(distance, path))
}

/// A power arrives: its script runs on the caster (K1 0x004fece0).
pub(crate) fn arrive(ctx: &mut Ctx<'_>, caster: ObjectId, arrival: Arrival) {
    let Arrival { mut cast, script, cost } = arrival;
    // A target that has moved meanwhile is hit where it is now.
    let target = ctx.world.objects.get(cast.target).map(Object::position);
    if ctx.world.objects.placed().contains(&cast.target) {
        cast.place = target.unwrap_or(cast.place);
    }
    let memory = |ctx: &mut Ctx<'_>, change: &dyn Fn(&mut Memory)| {
        if let Some(object) = ctx.world.objects.get_mut(caster) {
            change(&mut object.powers);
        }
    };
    memory(ctx, &|memory| (memory.last, memory.running, memory.cost) = (Some(cast), Some(cast.power), cost));
    ctx.run(script, caster);
    memory(ctx, &|memory| (memory.running, memory.is_by_item) = (None, false));
}

/// An object hears that a power is cast at it (K1 0x004fece0). One that harms makes enemies.
pub(crate) fn hear(ctx: &mut Ctx<'_>, id: ObjectId, caster: ObjectId, power: i32, is_harmful: bool) {
    let caster = responsible(ctx.world, caster);
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    object.powers.heard = Some(Heard { caster, power, is_harmful });
    let is_creature = object.object_type() == ObjectType::Creature;
    if is_harmful {
        combat::blame(ctx.world, id, caster);
    }
    if !combat::is_out(ctx.world, id) {
        ctx.run_hook(id, Hook::SpellCastAt);
    }
    if is_creature && is_harmful && caster.is_valid() {
        combat::announce(ctx, caster, id);
        effect::come_out(ctx, caster);
        combat::announce(ctx, id, caster);
    }
}

/// The creature that answers for what an object casts, if there is one.
fn responsible(world: &World, id: ObjectId) -> ObjectId {
    let is_creature = world.objects.get(id).is_some_and(|object| object.creature().is_some());
    if is_creature { id } else { ObjectId::INVALID }
}
