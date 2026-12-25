use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;
use ke_rules::{FlightPath, Gesture, Power};

use super::{Cast, Means, send};
use crate::animation::{self, Animation};
use crate::clock::Time;
use crate::combat::{self, state_mut};
use crate::effect::Kind;
use crate::movement::{Gait, Walk};
use crate::object::{Object, by_rules};
use crate::party::stealth;
use crate::script::Ctx;
use crate::task::{Progress, Task};

/// A power that somebody means to cast.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "PowerCasting")]
pub struct Casting {
    /// What, and at whom.
    pub what: Cast,
    /// By what means.
    pub means: Means,
    /// The path on which it flies, when a script wants another one than the power's own.
    pub path: Option<FlightPath>,
    /// Whether it is only for show. It looks like the real one, but nothing happens when it arrives.
    pub is_fake: bool,
}

/// What a creature does one after the other to cast a power.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "PowerOrder")]
pub enum Order {
    /// Get near enough, and then cast it.
    Begin(Casting),
    /// Go after the target of a power until it is near enough.
    Follow(Cast),
    /// Cast it.
    Cast(Casting, Stage),
}

impl Order {
    /// The number that scripts know it by.
    pub(crate) fn action(&self) -> Option<i32> {
        matches!(self, Self::Begin(_) | Self::Cast(..)).then_some(4)
    }
}

/// How far somebody has come with casting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "PowerStage")]
pub struct Stage {
    /// Whether the round is his.
    has_round: bool,
    /// The Force points that he has paid for it, once he has.
    paid: Option<i32>,
    /// Whether the power is on its way.
    is_released: bool,
}

/// Lets a creature cast a power when its turn for that comes: in a fight it does one thing in each round (K1 0x004f9460,
/// 0x004d39b0).
pub fn order(ctx: &mut Ctx<'_>, id: ObjectId, casting: Casting) {
    combat::enlist(ctx, id, Task::Power(Order::Begin(casting)));
    if let Some(state) =
        state_mut(&mut ctx.world.objects, id).filter(|state| !state.targets.chosen_for_power.is_valid())
    {
        state.targets.chosen_for_power = casting.what.target;
    }
}

/// Works on an order.
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, order: &mut Order, begun: Time) -> Progress {
    match order {
        Order::Begin(casting) => begin(ctx, id, casting),
        Order::Follow(what) => follow(ctx, id, what),
        Order::Cast(casting, stage) if ctx.world.objects.get(id).is_some_and(|object| object.creature().is_some()) => {
            cast(ctx, id, casting, stage, begun)
        }
        Order::Cast(casting, _) => cast_by_thing(ctx, id, casting),
    }
}

/// Whether somebody can cast it, and what he has to do first (K1 0x004f9460).
fn begin(ctx: &mut Ctx<'_>, id: ObjectId, casting: &Casting) -> Progress {
    let Some(state) = state_mut(&mut ctx.world.objects, id) else { return Progress::Over };
    (state.targets.chosen_for_power, state.targets.powered) = (ObjectId::INVALID, ObjectId::INVALID);
    let Cast { power, target, .. } = casting.what;
    let is_known = ctx.content.rules().is_some_and(|rules| rules.power(power).is_some());
    let is_there = !target.is_valid() || ctx.world.objects.placed().contains(&target);
    let takes_orders = ctx.world.objects.get(id).is_some_and(|object| object.commandable);
    if !is_known
        || !is_there
        || !takes_orders
        || !casting.is_fake && !(can_pay(ctx, id, casting) && notices(ctx, id, target))
    {
        return Progress::Over;
    }
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.targets.chosen_for_power = target;
    }
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.tasks.push_front(Task::Power(Order::Cast(*casting, Stage::default())));
    }
    approach(ctx, id, &casting.what);
    Progress::Over
}

/// Whether a creature has the Force points for it, or the ability.
fn can_pay(ctx: &Ctx<'_>, id: ObjectId, casting: &Casting) -> bool {
    match casting.means {
        Means::Free => true,
        Means::Ability => super::has_ability(ctx.world, id, casting.what.power),
        Means::Force(_) => super::can_afford(ctx.world, ctx.content, id, casting.what.power),
    }
}

/// Whether a creature knows where its target is. The party always does, and things don't hide.
fn notices(ctx: &Ctx<'_>, id: ObjectId, target: ObjectId) -> bool {
    let creature = |id| ctx.world.objects.get(id).and_then(Object::creature);
    let is_strange = creature(target).is_some() && target != id && !ctx.world.party.contains(id);
    !is_strange || creature(id).is_some_and(|creature| creature.routine.senses.of(target).is_some())
}

/// Lets a creature run until the target of a power is in range and in sight, before it does what it has to do else. When it
/// is near enough already, it stays (K1 0x004f9460).
pub fn approach(ctx: &mut Ctx<'_>, id: ObjectId, what: &Cast) {
    if !is_near(ctx, id, what, 0.0) {
        run_up(ctx, id, what, None);
    }
}

/// Goes on after a target that has moved out of range, for as long as that takes (K1 0x005103b0).
fn follow(ctx: &mut Ctx<'_>, id: ObjectId, what: &Cast) -> Progress {
    let is_gone = what.target.is_valid() && !ctx.world.objects.contains(what.target);
    if !is_gone && !combat::is_out(ctx.world, id) && !is_near(ctx, id, what, 0.1) {
        let pause = if ctx.world.party.leader() == id { 100 } else { 300 };
        run_up(ctx, id, what, Some(pause));
    }
    Progress::Over
}

/// Puts the way to the target before the other tasks, after a pause if there is one.
fn run_up(ctx: &mut Ctx<'_>, id: ObjectId, what: &Cast, pause: Option<u64>) {
    let Some(range) = range(ctx, id, what) else { return };
    let walk = Walk::to(goal(ctx, what)).toward(what.target).at(Gait::Run).within(range).until_in_sight();
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    object.tasks.push_front(Task::Power(Order::Follow(*what)));
    object.tasks.push_front(Task::Walk(walk));
    if let Some(pause) = pause {
        object.tasks.push_front(Task::Wait(pause));
    }
}

/// Whether the target is in the range of the power, give or take so many metres.
fn is_near(ctx: &Ctx<'_>, id: ObjectId, what: &Cast, slack: f32) -> bool {
    let Some(range) = range(ctx, id, what) else { return true };
    let to = goal(ctx, what);
    let from = ctx.world.objects.get(id).map_or(to, Object::position);
    from.distance_squared(to) <= (range + slack) * (range + slack)
}

/// How far away a target can be: as far as the power reaches, and the space that the two bodies need (K1 0x004eb3a0).
fn range(ctx: &Ctx<'_>, id: ObjectId, what: &Cast) -> Option<f32> {
    let space = |id| {
        let creature = ctx.world.objects.get(id).and_then(Object::creature)?;
        Some(ctx.content.bodies().body(creature.appearance).space - 0.1)
    };
    let power = ctx.content.rules()?.power(what.power)?;
    Some(space(id)? + power.range + space(what.target).unwrap_or(0.0))
}

fn goal(ctx: &Ctx<'_>, what: &Cast) -> Vec3 {
    ctx.world.objects.get(what.target).map_or(what.place, Object::position)
}

/// Casts a power: prepares it, pays for it, lets it go and comes to rest (K1 0x00514af0, K2 0x005b96f0).
///
/// Nothing that happens to the caster interrupts him, unless he falls, gets entangled or can't go on by himself.
fn cast(ctx: &mut Ctx<'_>, id: ObjectId, casting: &Casting, stage: &mut Stage, begun: Time) -> Progress {
    let Cast { power: number, target, .. } = casting.what;
    let Some(power) = ctx.content.rules().and_then(|rules| rules.power(number)) else { return Progress::Over };
    if combat::is_out(ctx.world, id) {
        return Progress::Over;
    }
    look_at(ctx, id, &casting.what);
    let is_dressed = by_rules(ctx.world, ctx.content, id, |it| it.is_dressed_for(power));
    let is_gone = target.is_valid() && (!ctx.world.objects.contains(target) || is_fallen(ctx, target));
    if is_dressed != Some(true) || is_gone {
        return Progress::Over;
    }
    // In K2 a trick on the mind of somebody can be played from hiding.
    const TRICKS: [u16; 6] = [181, 182, 184, 200, 201, 269];
    let is_secret = ctx.content.game() == Game::K2 && TRICKS.contains(&number.0);
    if !casting.is_fake && !is_secret {
        stealth::end(ctx.world, id);
    }
    if let Some(state) = state_mut(&mut ctx.world.objects, id) {
        state.targets.powered = target;
    }
    let [prepared, done, over] = {
        let (conjure, cast) = (u64::from(power.conjure_time), u64::from(power.cast_time));
        [conjure, conjure + cast, conjure + cast + u64::from(power.catch_time)]
    };
    stage.has_round =
        stage.has_round || combat::begin_deed(ctx, id, target, Some(number), over as i32, casting.is_fake);
    let elapsed = ctx.world.clock.now().since(begun);
    if elapsed == 0
        && let Some(object) = ctx.world.objects.get_mut(id)
    {
        object.powers.last = Some(casting.what);
    }
    if elapsed < prepared {
        animation::set(ctx.world, ctx.content, id, preparing(power), 1.0);
        return Progress::Going;
    }
    if !casting.is_fake && !stage.is_released && !ready(ctx, id, casting, stage) {
        return Progress::Over;
    }
    if elapsed < done || !stage.is_released {
        if let Some(clip) = letting_go(power) {
            animation::set(ctx.world, ctx.content, id, clip, 1.0);
        }
        if !stage.is_released {
            stage.is_released = true;
            if !casting.is_fake {
                combat::count_deed(ctx.world, id);
                send(ctx, id, &casting.what, casting.path, stage.paid.unwrap_or(0));
            }
        }
        return Progress::Going;
    }
    if elapsed < over {
        // Whoever has thrown his lightsaber catches it, and goes on to the next task with that.
        if power.is_caught {
            animation::set(ctx.world, ctx.content, id, Animation::CATCH_SABER, 1.0);
        }
    } else {
        animation::set(ctx.world, ctx.content, id, Animation::PAUSE, 1.0);
        combat::face(ctx.world, id, ObjectId::INVALID);
    }
    Progress::Over
}

/// Whether a target is dead or down. A door can't be.
fn is_fallen(ctx: &Ctx<'_>, target: ObjectId) -> bool {
    let is_creature = ctx.world.objects.get(target).is_some_and(|object| object.creature().is_some());
    is_creature && combat::is_out(ctx.world, target)
}

/// Turns to the target, or to the place.
fn look_at(ctx: &mut Ctx<'_>, id: ObjectId, what: &Cast) {
    if what.target.is_valid() {
        return combat::face(ctx.world, id, what.target);
    }
    if let Some(object) = ctx.world.objects.get_mut(id) {
        let towards = (what.place - object.position()).truncate().normalize_or_zero();
        if towards != Vec2::ZERO {
            object.orientation = towards.extend(0.0);
        }
    }
}

/// The caster pays, once. A net that he hangs in stops him after that.
fn ready(ctx: &mut Ctx<'_>, id: ObjectId, casting: &Casting, stage: &mut Stage) -> bool {
    if stage.paid.is_none() {
        let costs = matches!(casting.means, Means::Force(_));
        stage.paid = Some(if costs { super::pay(ctx, id, casting.what.power) } else { 0 });
    }
    let Some(object) = ctx.world.objects.get_mut(id) else { return false };
    if object.effects.has(Kind::Entangled) {
        animation::set(ctx.world, ctx.content, id, Animation::READY, 1.0);
        combat::face(ctx.world, id, ObjectId::INVALID);
        return false;
    }
    (object.powers.means, object.powers.is_by_item) = (casting.means, false);
    true
}

/// A placeable casts at once and for nothing (K1 0x00584ec0).
fn cast_by_thing(ctx: &mut Ctx<'_>, id: ObjectId, casting: &Casting) -> Progress {
    let is_known = ctx.content.rules().is_some_and(|rules| rules.power(casting.what.power).is_some());
    if ctx.world.is_dead(id) || !is_known {
        return Progress::Over;
    }
    let cast = Cast { place: goal(ctx, &casting.what), ..casting.what };
    if let Some(object) = ctx.world.objects.get_mut(id) {
        object.powers.last = Some(cast);
    }
    if !casting.is_fake {
        send(ctx, id, &cast, casting.path, 0);
    }
    Progress::Over
}

/// What the body does while a power is prepared.
fn preparing(power: &Power) -> Animation {
    match power.conjure_gesture {
        Gesture::Up => Animation::CAST_WIDE,
        Gesture::Dark => Animation::CAST_UP,
        Gesture::Throw => Animation::THROW_SABER,
        _ => Animation::CAST,
    }
}

/// What the body does while a power is cast, unless the power itself moves it.
fn letting_go(power: &Power) -> Option<Animation> {
    Some(match power.cast_gesture {
        Gesture::OnSelf => Animation::CAST_LOOP,
        Gesture::Dark => Animation::CAST_UP_LOOP,
        Gesture::Up => Animation::CAST_WIDE_LOOP,
        Gesture::Fury => Animation::FURY,
        Gesture::Crush => Animation::CRUSH,
        Gesture::MonsterFury => Animation::MONSTER_FURY,
        Gesture::Jump | Gesture::Monster => return None,
        Gesture::Plain | Gesture::Throw => Animation::THROW_SABER_LOOP,
    })
}
