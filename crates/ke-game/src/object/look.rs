//! Which body and which head a creature has: disguises, new bodies for good, and who has the player's face.

use ke_frame::ObjectId;
use ke_script::Action;

use super::{Creature, Object};
use crate::content::Content;
use crate::movement::{self, Line};
use crate::script::{Ctx, Table};
use crate::trigger;
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::DuplicateHeadAppearance, duplicate_head);
    table.k2(Action::ChangeObjectAppearance, |ctx: &mut Ctx<'_>, id: ObjectId, appearance: i32| {
        change_body(ctx.world, ctx.content, id, appearance);
    });
}

/// Gives a creature another body for good. Nothing happens to somebody in a disguise (K2 0x00585120).
pub(crate) fn change_body(world: &mut World, content: &Content, id: ObjectId, appearance: i32) {
    let creature = world.objects.get(id).and_then(Object::creature);
    if creature.is_some_and(|creature| creature.own_appearance.is_none()) {
        take_body(world, content, id, appearance);
        if world.objects.placed().contains(&id) {
            make_room(world, content, id);
        }
    }
}

/// Lets a creature look like another, and be as large and as fast (K1 0x004ee010). Loading a game brings its disguises
/// back; then the creature looks like that already.
pub(crate) fn disguise(world: &mut World, content: &Content, id: ObjectId, appearance: i32, is_new: bool) {
    let Some(creature) = creature_mut(world, id).filter(|creature| creature.own_appearance.is_none()) else { return };
    creature.own_appearance = Some(creature.appearance);
    take_body(world, content, id, appearance);
    if is_new {
        make_room(world, content, id);
    }
}

/// Gives a creature its own looks back (K1 0x004ee150).
pub(crate) fn undisguise(world: &mut World, content: &Content, id: ObjectId) {
    if let Some(own) = creature_mut(world, id).and_then(|creature| creature.own_appearance.take()) {
        take_body(world, content, id, own);
        make_room(world, content, id);
    }
}

fn take_body(world: &mut World, content: &Content, id: ObjectId, appearance: i32) {
    if let Some(creature) = creature_mut(world, id) {
        creature.appearance = appearance;
        creature.movement.speed = content.bodies().body(appearance).speed.into();
    }
}

/// Moves a creature to where there is room for its new body.
fn make_room(world: &mut World, content: &Content, id: ObjectId) {
    /// How far away that may be, in metres.
    const REACH: f32 = 20.0;
    let Some(place) = world.objects.get(id).map(Object::position) else { return };
    if let Some(place) = movement::safe_place(world, content, id, place, REACH, Line::Free) {
        trigger::jump(world, id, place);
    }
}

/// Gives a creature the head of another one. No script takes it back (K1 0x00546f90).
fn duplicate_head(ctx: &mut Ctx<'_>, to: ObjectId, from: ObjectId) {
    let Some(from) = ctx.world.objects.get(from).and_then(Object::creature) else { return };
    let look = ctx.content.looks().creature(from.appearance);
    let head = look.and_then(|look| look.head(from.face.is_second)).and_then(|head| u8::try_from(head).ok());
    if let (Some(creature), Some(_)) = (creature_mut(ctx.world, to), head) {
        creature.face.head = head;
    }
}

/// Gives everybody in the area who has the same head as the player's character another one. The character itself isn't there
/// yet (K1 0x004b5c50, 0x00508820).
pub(crate) fn tell_apart(world: &mut World, content: &Content, player: ObjectId) {
    let head = |appearance: i32| content.looks().creature(appearance)?.head(false);
    let of = |world: &World, id: ObjectId| {
        let creature = world.objects.get(id)?.creature()?;
        head(creature.own_appearance.unwrap_or(creature.appearance))
    };
    let Some(face) = world.objects.get(player).and_then(Object::creature).and_then(|player| head(player.appearance))
    else {
        return;
    };
    let doubles: Vec<ObjectId> =
        world.objects.placed().iter().copied().filter(|id| of(world, *id) == Some(face)).collect();
    for id in doubles {
        if let Some(double) = creature_mut(world, id) {
            double.face.is_second = true;
        }
    }
}

fn creature_mut(world: &mut World, id: ObjectId) -> Option<&mut Creature> {
    world.objects.get_mut(id)?.creature_mut()
}
