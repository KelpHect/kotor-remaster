//! What throws a body through the air: a push of the Force, or a leap that it helps with.

use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use super::follow;
use super::sweep::Contact;
use super::terrain::{Terrain, Walker, Way};
use super::walk::STEP;
use crate::content::Content;
use crate::object::Object;
use crate::trigger;
use crate::world::World;

/// Somebody flies to a place. He can't do anything about that.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub(super) struct Leap {
    to: Vec2,
    /// In metres per second.
    speed: f32,
}

/// How fast the Force throws somebody, in metres per second (K1 0x0051c0d0).
const SPEED: f32 = 25.0;

/// What stops somebody who is pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The first wall, thing or person on the way.
    Anything,
    /// Nothing at all.
    Nothing,
}

/// Throws a creature so many metres away from a place, which it faces then (K1 0x004e3800, K2 0x005a7e70).
pub(crate) fn push(world: &mut World, content: &Content, id: ObjectId, center: Vec3, distance: f32, stop: Stop) {
    let Some(walker) = Walker::of(world, content, id) else { return };
    let Some(object) = world.objects.get_mut(id) else { return };
    let from = object.position();
    let direction = (from - center).normalize_or_zero();
    object.orientation = -direction;
    let (start, end) = (from.truncate(), (from + direction * distance).truncate());
    let mut terrain = Terrain::new(world, content);
    let to = match terrain.way_and_contact(&walker, start, end) {
        (Way::Clear, _) => end,
        _ if stop == Stop::Nothing => end,
        (_, Some(Contact::Wall { place, .. })) => place,
        // The body flies on until its front reaches the corner, and a millimetre more (K1 0x005972b0).
        (_, Some(Contact::Corner(corner))) => {
            let way = (end - start).normalize_or_zero();
            start + way * ((corner - start).dot(way) + 0.001 - walker.body.radius)
        }
        (_, Some(Contact::Inside) | None) => start,
    };
    take_off(world, content, &mut terrain, id, Leap { to, speed: SPEED });
}

/// Lets a creature leap to a place, which takes a third of a second however far it is (K1 0x0051c0d0).
pub(crate) fn leap(world: &mut World, content: &Content, id: ObjectId, to: Vec3) {
    const SECONDS: f32 = 0.33;
    let Some(from) = world.objects.get(id).map(Object::position) else { return };
    let speed = (to - from).truncate().length() / SECONDS;
    let mut terrain = Terrain::new(world, content);
    take_off(world, content, &mut terrain, id, Leap { to: to.truncate(), speed });
}

fn take_off<'a>(world: &mut World, content: &'a Content, terrain: &mut Terrain<'a>, id: ObjectId, leap: Leap) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        (creature.movement.leap, creature.movement.route) = (Some(leap), None);
    }
    fly(world, content, terrain, id);
}

/// Whether somebody is in the air.
pub(super) fn is_flying(object: &Object) -> bool {
    object.creature().is_some_and(|creature| creature.movement.leap.is_some())
}

/// Moves somebody who is in the air by one step.
pub(super) fn fly<'a>(world: &mut World, content: &'a Content, terrain: &mut Terrain<'a>, id: ObjectId) {
    let Some(object) = world.objects.get(id) else { return };
    let Some(Leap { to, speed }) = object.creature().and_then(|creature| creature.movement.leap) else { return };
    let from = object.position().truncate();
    let (way, length) = (to - from, speed * STEP);
    let is_there = way.length() <= length;
    let place = terrain.on_floor(if is_there { to } else { from + way.normalize_or_zero() * length });
    trigger::walk(world, id, place);
    terrain.set_position(id, place);
    if world.party.leader() == id
        && let Some(walker) = Walker::of(world, content, id)
    {
        follow::leave_trail(world, content, terrain, &walker);
    }
    if is_there {
        if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
            creature.movement.leap = None;
        }
        follow::begin_anew(world, id);
    }
}
