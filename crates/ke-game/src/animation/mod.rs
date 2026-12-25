//! What bodies do: which clips play on creatures, doors and placeables, since when, and how fast.
//!
//! The rules say what an object does, by a number: an [`Animation`]. Everything else follows from that at the end of the
//! step, as on the original's client: which clip the object's own model has for it, what comes between two of them, and what
//! a body does when nobody asks anything of it.
//!
//! | You want | Use |
//! |---|---|
//! | an object to do something from now on, or once | [`set`] |
//! | an object to twitch or the like while it goes on | [`on_top`] |
//! | a creature to stand ready for a fight, or at ease | [`set_ready`] |
//! | a creature to lie, sleep or sway instead of standing about | [`set_ambient`] |
//! | somebody to act in a conversation | [`act`], [`stop_acting`], [`is_acting`] |
//! | a head to follow somebody | [`look_at`] |
//! | the length of a clip, or when something happens in it | [`millis`], [`millis_to`] |
//!
//! Doors and placeables need none of the first: they are looked at in every step, and their clips follow their state.

mod body;
mod clips;
mod events;
mod gait;
pub(crate) mod handlers;
pub(crate) mod hands;
mod manner;
mod number;
mod plays;
pub(crate) mod scenery;
mod state;
mod things;
mod veil;

use std::f32::consts::FRAC_PI_2;

use ke_formats::{Game, ResRef};
use ke_frame::{EffectLook, EffectTarget, ObjectId};
use ke_math::real::{asin, atan2};
use ke_math::{Quat, Vec2, Vec3};

pub use clips::Clip;
pub use manner::{Ambient, Manner};
pub use number::{Animation, Wield};
pub use plays::{Play, Plays};
pub use scenery::Scenery;
pub use state::State;
pub(crate) use things::{pose, shown};

pub(crate) use clips::{Models, Rows};
pub(crate) use gait::Stand;
pub(crate) use handlers::{Task, work};
pub(crate) use number::Stance;

use body::Body;
use hands::{Scene, Switching};
use state::Moment;

use crate::ambience;
use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::movement;
use crate::object::Object;
use crate::random::Random;
use crate::script::Ctx;
use crate::world::World;

/// The turn of a model that looks this way. Models are made to look along +Y.
pub(crate) fn turn_to_face(direction: Vec3) -> Quat {
    Quat::from_rotation_z(atan2(direction.y.into(), direction.x.into()) as f32 - FRAC_PI_2)
}

/// How many steps a clip that is as long as a second takes.
const STEPS_PER_SECOND: f64 = crate::clock::Clock::STEPS_PER_SECOND as f64;

/// Lets an object do something: from now on, when it is a loop, or once. A speed of 1 is that of the clip.
///
/// Whoever is dead or down does nothing any more but lie there. A creature that is asleep, stunned or the like does that
/// instead of standing about, and one with less than a fifth of its hit points limps (K1 0x004f0d70, K2 0x0056d350).
pub fn set(world: &mut World, content: &Content, id: ObjectId, animation: Animation, speed: f32) {
    let is_down = is_down(world, id);
    let Some(object) = world.objects.get_mut(id) else { return };
    let Some(body) = Body::of(object, content) else { return };
    let is_wounded = is_wounded(object, content);
    let animation = object.creature().map_or(animation, |creature| creature.manner.show(animation, is_wounded));
    if let (Some(placeable), Some(pose)) = (object.placeable_mut(), pose(animation)) {
        placeable.pose = pose;
    }
    if is_down && !matches!(animation, Animation::DEAD | Animation::DEAD_ON_FACE | Animation::DEAD_PRONE) {
        return;
    }
    object.animation.want(animation, speed, &body);
}

/// Whether nobody can move this creature any more: it is dead, or a member of the party that is down (K1 0x004ef890).
fn is_down(world: &World, id: ObjectId) -> bool {
    let has_no_life = world.objects.get(id).is_some_and(|object| object.hit_points < 1);
    world.is_dead(id) || world.party.contains(id) && has_no_life
}

/// Whether a creature moves as if it was in pain (K1 0x004eff30).
pub(crate) fn is_wounded(object: &Object, content: &Content) -> bool {
    let Some(creature) = object.creature().filter(|_| has_few_points(object)) else { return false };
    !content.looks().creature(creature.appearance).is_some_and(|look| look.hides_wounds)
}

/// Whether an object has less than a fifth of its hit points.
fn has_few_points(object: &Object) -> bool {
    object.max_hit_points > 0 && object.hit_points as f32 / (object.max_hit_points as f32) < 0.2
}

/// Lets a creature stand ready for a fight, with its weapons out, or at ease again.
pub fn set_ready(world: &mut World, content: &Content, id: ObjectId, is_ready: bool) {
    let creature = world.objects.get_mut(id).and_then(Object::creature_mut);
    let Some(creature) = creature else { return };
    if is_ready {
        // Nobody looks at others in a fight.
        creature.manner.stand.follows = None;
    }
    if std::mem::replace(&mut creature.manner.is_ready, is_ready) != is_ready {
        set(world, content, id, Animation::PAUSE, 1.0);
    }
}

/// Lets the head of a creature follow somebody for as long as that one is no more than so many metres away, or nobody any
/// more. Not every head can do that, and nobody does it in a fight (K1 0x006146e0).
pub fn look_at(world: &mut World, id: ObjectId, target: Option<ObjectId>, reach: f32) {
    let creature = world.objects.get_mut(id).and_then(Object::creature_mut);
    if let Some(creature) = creature.filter(|creature| !creature.manner.is_ready) {
        creature.manner.stand.follows = target.map(|target| (target, reach));
    }
}

/// Lets an object do something once on top of what it does, such as twitching from a hit while it walks on. Nobody asks what
/// it does then: it is still the same.
pub fn on_top(world: &mut World, content: &Content, id: ObjectId, animation: Animation) {
    let now = Moment { time: world.clock.now(), step: world.clock.step() };
    let Some(object) = world.objects.get_mut(id) else { return };
    if let Some(body) = Body::of(object, content) {
        object.animation.on_top(animation, now, &body);
    }
}

/// Lets an object do something once, unless it does something else once at the moment.
pub(crate) fn once(world: &mut World, content: &Content, id: ObjectId, animation: Animation) {
    let now = Moment { time: world.clock.now(), step: world.clock.step() };
    let Some(object) = world.objects.get_mut(id) else { return };
    if let Some(body) = Body::of(object, content).filter(|body| !body.traits(object.animation.now()).once) {
        object.animation.once(animation, now, &body);
    }
}

/// Changes what a creature does instead of standing about (K1 0x004f28d0).
pub fn set_ambient(world: &mut World, content: &Content, id: ObjectId, ambient: Ambient) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.manner.ambient = ambient;
        set(world, content, id, Animation::PAUSE, 1.0);
    }
}

/// Lets an object act in a conversation. What it does ends, and the animation starts at once (K1 0x006313a0).
pub fn act(world: &mut World, content: &Content, id: ObjectId, animation: Animation) {
    let now = Moment { time: world.clock.now(), step: world.clock.step() };
    let Some(object) = world.objects.get_mut(id) else { return };
    let Some(body) = Body::of(object, content) else { return };
    object.animation.act(animation, now, &body);
}

/// Lets an object that acted in a conversation do again what the rules want of it (K1 0x00631b70).
pub fn stop_acting(world: &mut World, content: &Content, id: ObjectId) {
    let is_creature = world.objects.get(id).is_some_and(|object| object.creature().is_some());
    let own = world.objects.get(id).map_or(Animation::PAUSE, |object| object.animation.wanted());
    act(world, content, id, if is_creature { Animation::PAUSE } else { own });
}

/// Lends an actor of a conversation the clips of another model, which it plays before its own (K1 0x0062c620).
pub(crate) fn lend_clips(world: &mut World, id: ObjectId, model: ResRef) {
    if let Some(object) = world.objects.get_mut(id) {
        object.animation.stunt = Some(model);
    }
}

/// Takes them away again. Whatever played ends at once (K1 0x0062c6f0).
pub(crate) fn take_back_clips(world: &mut World, content: &Content, id: ObjectId) {
    let now = Moment { time: world.clock.now(), step: world.clock.step() };
    let Some(object) = world.objects.get_mut(id) else { return };
    object.animation.stunt = None;
    let Some(body) = Body::of(object, content) else { return };
    object.animation.start_over(now, &body);
}

/// Whether an object does something that belongs to a conversation, once or in a loop (K1 0x0063c4a0).
pub fn is_acting(world: &World, content: &Content, id: ObjectId) -> bool {
    let now = world.objects.get(id).map(|object| object.animation.now());
    now.is_some_and(|animation| content.animations().is_in_conversation(animation))
}

/// How long the clip takes that the model of an object has for an animation, in milliseconds. 0 when it has none.
pub fn millis(content: &Content, object: &Object, animation: Animation) -> u32 {
    Body::of(object, content).map_or(0, |body| body.millis(animation) as u32)
}

/// How long it takes from the start of that clip to the first event with this name, in milliseconds. When there is none in
/// the clip, it is the time to its end.
pub fn millis_to(content: &Content, object: &Object, animation: Animation, event: &str) -> u32 {
    let clip = Body::of(object, content).and_then(|body| body.clip(animation)).map(|(_, clip)| clip);
    let found = clip.iter().flat_map(|clip| &clip.events).find(|found| found.name.eq_ignore_ascii_case(event));
    found.map_or_else(|| millis(content, object, animation), |event| (event.time * 1000.0) as u32)
}

/// Forgets what the picture showed of an object, because it comes into the area.
pub(crate) fn begin_anew(object: &mut Object) {
    object.animation.begin_anew();
    if let Some(creature) = object.creature_mut() {
        let manner = &mut creature.manner;
        (manner.hands, manner.stand, manner.is_veiled) = Default::default();
    }
}

/// Lets somebody light its blades and whirl its weapon. It counts as ready for a fight for a while after that. The player
/// can do so in both games, and scripts of K2 can ask for it (K1 0x005f4460, K2 0x0066b8a0).
pub(crate) fn flourish(ctx: &mut Ctx<'_>, id: ObjectId) {
    /// How long it takes somebody who stands, in milliseconds.
    const LENGTH: u32 = 1500;
    /// For so long nobody does it again, in milliseconds. Only K2.
    const REST: u64 = 1000;
    let now = Moment { time: ctx.world.clock.now(), step: ctx.world.clock.step() };
    let is_k2 = ctx.content.game() == Game::K2;
    if is_down(ctx.world, id) {
        return;
    }
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let place = object.position();
    let Some(manner) = object.creature_mut().map(|creature| &mut creature.manner) else { return };
    let can_whirl = match manner.stance(ctx.content).wield {
        Wield::Blade | Wield::TwoHanded | Wield::TwoBlades => true,
        Wield::Baton | Wield::Unarmed => false,
        _ => is_k2,
    };
    if !can_whirl || is_k2 && manner.whirled.is_some_and(|last| now.time.since(last) < REST) {
        return;
    }
    manner.whirled = Some(now.time);
    if !manner.hands.is_overridden {
        let mut scene = Scene { now, content: ctx.content, place, sounds: &mut ctx.output.sounds };
        manner.hands.switch(true, Switching::Slowly, &mut scene);
    }
    combat::alarm(ctx, id, false);
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let Some(body) = Body::of(object, ctx.content) else { return };
    let traits = body.traits(object.animation.now());
    if traits.walking || traits.running {
        object.animation.on_top(Animation::FLOURISH, now, &body);
    } else {
        object.animation.once_now(Animation::FLOURISH_STANDING, LENGTH, now, &body);
    }
}

/// Lets a script decide about the blades in somebody's hands, or gives that back to the fights (K1 0x0060fb80).
fn override_blades(ctx: &mut Ctx<'_>, id: ObjectId, overrides: bool, is_on: bool, switching: Switching) {
    let now = Moment { time: ctx.world.clock.now(), step: ctx.world.clock.step() };
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let place = object.position();
    let Some(hands) = object.creature_mut().map(|creature| &mut creature.manner.hands) else { return };
    if overrides {
        hands.switch(is_on, switching, &mut Scene { now, content: ctx.content, place, sounds: &mut ctx.output.sounds });
    }
    hands.is_overridden = overrides;
}

/// Lets every body in the area go on with what it does, also those that are gone and still to be seen.
pub(crate) fn advance(ctx: &mut Ctx<'_>) {
    let now = Moment { time: ctx.world.clock.now(), step: ctx.world.clock.step() };
    let world = &*ctx.world;
    let may_change = |id: &ObjectId| {
        let facing = |object: &Object| movement::facing(world, *id).unwrap_or(object.orientation);
        world.objects.get(*id).is_some_and(|object| may_change(object, facing(object), now))
    };
    let busy: Vec<ObjectId> = world.objects.placed().iter().copied().filter(may_change).collect();
    for id in busy {
        let is_down = is_down(ctx.world, id);
        hold(ctx, id, is_down, now);
        let (opponent, facing) = (opponent(ctx.world, id), movement::facing(ctx.world, id));
        let World { objects, party, .. } = &mut *ctx.world;
        let Some(object) = objects.get_mut(id) else { continue };
        if !is_down {
            // The player's hand turns the leader, so its picture isn't behind.
            let is_steered = party.leader() == id && object.tasks.is_empty();
            let facing = facing.unwrap_or(object.orientation);
            turn(object, facing, opponent, is_steered, now, ctx.content);
        }
        lean(object, is_down, ctx.content);
        veil::follow(ctx, id, now);
        let World { objects, random, .. } = &mut *ctx.world;
        let Some(object) = objects.get_mut(id) else { continue };
        let dies = go_on(object, is_down, now, ctx.content, &mut random.motions);
        if dies {
            dissolve(ctx, id);
        }
        events::hear(ctx, id, now.step);
    }
    if let Some(leader) = ctx.world.objects.get(ctx.world.party.leader())
        && ctx.world.area.scenery.see_from(leader.position(), ctx.world.area.name, ctx.content)
    {
        ambience::enter_room(ctx);
    }
    let World { ghosts, random, .. } = &mut *ctx.world;
    for object in ghosts.objects_mut() {
        lean(object, true, ctx.content);
        go_on(object, true, now, ctx.content, &mut random.motions);
    }
}

/// Whether the picture of an object may change in this step. Most objects only stand there, and for them this is all that a
/// step costs.
fn may_change(object: &Object, facing: Vec3, now: Moment) -> bool {
    let state = &object.animation;
    let Some(creature) = object.creature() else {
        let is_outdated = shown(object).is_some_and(|shown| shown != state.wanted());
        let has_body = object.door().is_some() || object.placeable().is_some() || object.trap().is_some();
        return is_outdated || has_body && state.is_busy(now);
    };
    let manner = &creature.manner;
    let stands = matches!(state.now(), Animation::PAUSE | Animation::PAUSE_INJURED);
    state.is_busy(now)
        || manner.stand.is_behind(object.position(), facing)
        || manner.is_due(state, now.time)
        || manner.hands.may_change(creature)
        || veil::is_outdated(object)
        || creature.combat.faces.is_valid()
        || object.hit_points < 1
        || stands && has_few_points(object) != (state.now() == Animation::PAUSE_INJURED)
        || state.plays().iter().any(|play| play.has_events)
}

/// Lets a creature show what it holds in its hands.
fn hold(ctx: &mut Ctx<'_>, id: ObjectId, is_down: bool, now: Moment) {
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let (hands, is_ready) = (&creature.manner.hands, creature.manner.is_ready() && !is_down);
    let is_outdated = hands.is_outdated(creature);
    if !is_outdated && !hands.is_busy() && !hands.hums() && !hands.expects(is_ready) {
        return;
    }
    let place = object.position();
    let mut scene = Scene { now, content: ctx.content, place, sounds: &mut ctx.output.sounds };
    let mut hands = if is_outdated {
        hands.taking_up(creature, &ctx.world.objects, object.animation.is_there(), &mut scene)
    } else {
        hands.clone()
    };
    hands.get_ready(is_ready, &mut scene);
    hands.advance(&mut scene);
    if let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.manner.hands = hands;
    }
}

/// Where the one stands that a creature fights with.
fn opponent(world: &World, id: ObjectId) -> Option<Vec3> {
    let opponent = world.objects.get(id)?.creature()?.combat.faces;
    world.objects.get(opponent).map(Object::position)
}

/// Turns the picture of a creature to where the creature looks. In a fight that is always the opponent, and nobody waits
/// for it (K1 0x0061a980, 0x00611850). Whoever is stunned or the like stays as it is.
fn turn(object: &mut Object, facing: Vec3, opponent: Option<Vec3>, is_steered: bool, now: Moment, content: &Content) {
    let way = opponent.map(|opponent| opponent - object.position()).filter(|way| way.truncate() != Vec2::ZERO);
    let Some(towards) = way.unwrap_or(facing).truncate().extend(0.0).try_normalize() else { return };
    let Some(creature) = object.creature_mut().filter(|creature| creature.manner.ambient == Ambient::None) else {
        return;
    };
    if creature.manner.stand.facing() == Some(towards) {
        return creature.manner.stand.arrive(facing);
    }
    let Some(body) = Body::of(object, content) else { return };
    let traits = body.traits(object.animation.now());
    let goes = traits.walking || traits.running;
    let mut state = std::mem::take(&mut object.animation);
    if let Some(creature) = object.creature_mut() {
        let stand = &mut creature.manner.stand;
        if way.is_some() || is_steered && goes {
            stand.turn_at_once(towards);
        } else {
            stand.turn(towards, &mut state, now, &body);
        }
    }
    object.animation = state;
}

/// Lets bodies lie along the slope under them, unless it is hardly one or too steep. A few kinds of creature also stand and
/// walk that way (K1 0x0061ad60).
fn lean(object: &mut Object, is_down: bool, content: &Content) {
    let place = object.position();
    let Some(creature) = object.creature_mut() else { return };
    let leans = content.looks().creature(creature.appearance).is_some_and(|look| look.leans);
    // How far the floor looks up, in degrees. 90 is level.
    let range = match (is_down, leans) {
        (true, _) => Some(65.0..=80.0),
        (false, true) => Some(40.0..=90.0),
        (false, false) => None,
    };
    let floor = range.as_ref().and_then(|_| content.ground()?.floor(place.truncate()));
    let up = floor.map(|floor| floor.normal).filter(|normal| {
        let elevation = asin(normal.z.clamp(-1.0, 1.0).into()).to_degrees();
        range.is_some_and(|range| range.contains(&elevation))
    });
    let stand = &mut creature.manner.stand;
    if up.is_some() || stand.tilt() != Quat::IDENTITY {
        stand.lean(up.unwrap_or(Vec3::Z));
    }
}

/// Some creatures go up in smoke when they die, such as droids (K1 0x0063e930).
fn dissolve(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some(object) = ctx.world.objects.get(id) else { return };
    let look = object.creature().and_then(|creature| ctx.content.looks().creature(creature.appearance));
    if let Some((row, node)) = look.and_then(|look| look.death) {
        effect::flash(ctx.world, EffectLook::Row(row), EffectTarget::Node(id, node));
    }
}

/// Lets an object go on with what it does, and says whether it begins to die.
fn go_on(object: &mut Object, is_down: bool, now: Moment, content: &Content, random: &mut Random) -> bool {
    let shown = match object.creature() {
        Some(creature) if !object.animation.is_there() => {
            Some(creature.manner.show(object.animation.wanted(), is_wounded(object, content)))
        }
        _ => shown(object),
    };
    let shown = shown.filter(|shown| *shown != object.animation.wanted());
    let place = object.position();
    let Some(body) = Body::of(object, content) else { return false };
    let mut state = std::mem::take(&mut object.animation);
    let lay_dead = !state.is_there() || state.lies_dead();
    if let Some(shown) = shown {
        state.want(shown, 1.0, &body);
    }
    state.advance(now, &body);
    let hides_items = body.traits(state.now()).hides_items;
    if let Some(creature) = object.creature_mut() {
        creature.manner.hands.is_hidden = hides_items;
        let strides = content.looks().creature(creature.appearance).map(|look| look.strides).unwrap_or_default();
        if let Some(ground) = creature.manner.stand.covered(place) {
            state.keep_pace(ground, strides, now, &body);
        }
    }
    if !is_down {
        let is_wounded = is_wounded(object, content);
        if let Some(creature) = object.creature_mut() {
            creature.manner.advance(&mut state, now, &body, is_wounded, random);
        }
    }
    let dies = !lay_dead && state.lies_dead();
    object.animation = state;
    dies
}
