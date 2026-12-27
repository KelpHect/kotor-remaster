//! K2: creatures that go where a companion goes, such as Bao-Dur's remote. Nobody leads them, and they don't count as members
//! of the party.

use ke_formats::objects::Utc;
use ke_formats::{ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::{Action, Location, Text};

use super::roster::{self, Stored};
use super::{MOST, known};
use crate::area::{self, Arrival};
use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::faction;
use crate::item::Furnish;
use crate::movement::{self, Line};
use crate::object::{Object, template};
use crate::script::{Ctx, Table};
use crate::turn::Level;
use crate::world::World;

/// The faction of puppets.
const FACTION: i32 = 23;
/// The row of `creaturespeed.2da` for puppets.
const SPEED: i32 = 6;

/// Somebody who can go along with a companion.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Puppet {
    /// Whether the party has it.
    pub available: bool,
    /// The creature, while it is in the world.
    pub object: ObjectId,
    /// What it is when it comes into the world the next time.
    pub stored: Option<Stored>,
    /// Whether its companion travels with the party now.
    pub is_along: bool,
}

/// The puppet with this number, if the party has it.
fn available(world: &mut World, number: i32) -> Option<(usize, &mut Puppet)> {
    let slot = usize::try_from(number).ok()?;
    let puppet = world.party.puppets.get_mut(slot)?;
    puppet.available.then_some((slot, puppet))
}

/// The part of a creature that says what it has to do with the party.
fn membership(world: &World, id: ObjectId) -> Option<&super::Membership> {
    world.objects.get(id).and_then(Object::creature).map(|creature| &creature.membership)
}

/// Gives the party a creature as a puppet: a copy of it is kept (K2 0x005fa3b0).
fn make_available(world: &mut World, number: i32, id: ObjectId) -> bool {
    let Some(slot) = usize::try_from(number).ok().filter(|slot| *slot < world.party.puppets.len()) else {
        return false;
    };
    if world.party.puppets[slot].available {
        return false;
    }
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return false };
    creature.movement.speed = SPEED;
    faction::join(world, id, FACTION);
    let stored = Stored::of(&world.objects, id);
    let puppet = &mut world.party.puppets[slot];
    (puppet.available, puppet.stored) = (true, stored);
    true
}

/// The same with a creature that nobody ever sees (K2 0x005fa740).
fn make_available_from_template(world: &mut World, content: &Content, number: i32, name: ResRef) -> bool {
    let Some(from) = content.get::<Utc>(ResId::new(name, ResType::UTC)) else { return false };
    let Some(mut object) = template::creature(from, content, &mut world.random.turns) else { return false };
    object.template = name;
    let id = world.add(object);
    from.furnish(world, content, id);
    let done = make_available(world, number, id);
    roster::take_out(world, id);
    done
}

/// Gives the party a puppet that belongs to a companion who isn't in the world.
pub(crate) fn attach(world: &mut World, content: &Content, number: u8, name: ResRef, companion: u8) -> bool {
    let owner = world.party.companions.get_mut(usize::from(companion)).and_then(|owner| owner.stored.as_mut());
    let Some(owner) = owner.and_then(|owner| owner.creature.creature_mut()) else { return false };
    owner.membership.puppet = Some(number);
    make_available_from_template(world, content, number.into(), name)
}

/// Brings a puppet into the area, at a place or where it was last (K2 0x005fd810).
fn spawn(world: &mut World, content: &Content, slot: usize, place: Option<Location>) -> ObjectId {
    let puppet = &mut world.party.puppets[slot];
    if !puppet.object.is_valid() {
        let Some(stored) = puppet.stored.take() else { return ObjectId::INVALID };
        let id = stored.make(world);
        combat::resurrect(world, id, 0);
        let puppet = &mut world.party.puppets[slot];
        (puppet.object, puppet.stored) = (id, Some(stored));
    }
    let id = world.party.puppets[slot].object;
    let Some(object) = world.objects.get_mut(id) else { return id };
    object.tasks.clear();
    let place = place.unwrap_or(Location { position: object.position(), orientation: object.orientation });
    object.orientation = place.orientation;
    let position = movement::safe_place(world, content, id, place.position, 20.0, Line::Free);
    world.objects.set_position(id, position.unwrap_or(place.position));
    area::enter(world, id, Arrival::Quiet);
    id
}

/// Lets a puppet travel along. There is room for two (K2 0x005f8f90).
fn add_along(world: &mut World, slot: usize, id: ObjectId) -> bool {
    let puppets = &world.party.puppets;
    let is_other = |(number, other): (usize, &Puppet)| number != slot && other.object == id;
    if puppets.iter().filter(|puppet| puppet.is_along).count() >= MOST
        || !puppets[slot].available
        || puppets[slot].is_along
        || puppets.iter().enumerate().any(is_other)
        || membership(world, id).is_none()
    {
        return false;
    }
    let puppet = &mut world.party.puppets[slot];
    (puppet.object, puppet.is_along) = (id, true);
    set_puppet(world, id, true);
    true
}

/// A puppet has its turns with the party.
fn set_puppet(world: &mut World, id: ObjectId, is_puppet: bool) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.membership.is_puppet = is_puppet;
        world.turns.set(id, if is_puppet { Level::Party } else { Level::Alert });
    }
}

/// The companion `id` has joined: its puppet comes with it (K2 0x005f8d80).
pub(super) fn come_with(world: &mut World, content: &Content, id: ObjectId) {
    let Some(number) = membership(world, id).and_then(|membership| membership.puppet) else { return };
    let Some(object) = world.objects.get(id) else { return };
    let place = Location { position: object.position(), orientation: object.orientation };
    if let Some((slot, _)) = available(world, number.into()) {
        let puppet = spawn(world, content, slot, Some(place));
        add_along(world, slot, puppet);
    }
}

/// The companion `id` goes: its puppet is stored and disappears (K2 0x005f8b00, 0x005f8c60).
pub(super) fn leave_with(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some(number) = membership(ctx.world, id).and_then(|membership| membership.puppet) else { return };
    let slot = usize::from(number);
    if !ctx.world.party.puppets.get(slot).is_some_and(|puppet| puppet.available && puppet.is_along) {
        return;
    }
    let id = ctx.world.party.puppets[slot].object;
    effect::clear(ctx, id);
    set_puppet(ctx.world, id, false);
    store(ctx.world, slot);
    ctx.world.party.puppets[slot].is_along = false;
    ctx.world.party.puppets[slot].object = ObjectId::INVALID;
    roster::fade_out(ctx.world, id);
}

/// Keeps what a puppet is now for the next time.
fn store(world: &mut World, slot: usize) {
    let id = world.party.puppets[slot].object;
    if let Some(stored) = Stored::of(&world.objects, id) {
        world.party.puppets[slot].stored = Some(stored);
    }
}

/// Stores all puppets, and takes those out of the world that go along (K2 0x005f7ec0).
pub(super) fn leave_module(world: &mut World) {
    for slot in 0..world.party.puppets.len() {
        store(world, slot);
        let puppet = &mut world.party.puppets[slot];
        let (id, is_along) = (std::mem::take(&mut puppet.object), puppet.is_along);
        if is_along {
            world.objects.unplace(id);
            roster::take_out(world, id);
        }
    }
}

/// Makes those anew that go along (K2 0x005f9220).
pub(super) fn enter_module(world: &mut World, content: &Content) {
    for slot in 0..world.party.puppets.len() {
        if world.party.puppets[slot].is_along {
            let id = spawn(world, content, slot, None);
            set_puppet(world, id, true);
        }
    }
}

/// Puts those that go along beside whom they belong to, when the party has arrived (K2 0x005f9a20).
pub(super) fn gather(world: &mut World, content: &Content) {
    let along = world.party.puppets.iter().filter(|puppet| puppet.is_along).map(|puppet| puppet.object);
    for id in along.collect::<Vec<_>>() {
        let Some(owner) = world.objects.get(owner(world, id)) else { continue };
        let (place, orientation) = (owner.position(), owner.orientation);
        movement::put(world, content, id, place, 10.0);
        if let Some(puppet) = world.objects.get_mut(id) {
            puppet.orientation = orientation;
        }
    }
}

/// Whom a puppet belongs to: one of the companions who travel along, or the player's character (K2 0x005ff2c0).
pub(crate) fn owner(world: &World, puppet: ObjectId) -> ObjectId {
    let party = &world.party;
    let Some(slot) = party.puppets.iter().position(|it| puppet.is_valid() && it.object == puppet) else {
        return ObjectId::INVALID;
    };
    let joined = party.joined.iter().map(|companion| party.companions[usize::from(*companion)].object);
    let is_owner = |id: &ObjectId| membership(world, *id).is_some_and(|it| it.puppet.map(usize::from) == Some(slot));
    joined.chain([party.player]).find(is_owner).unwrap_or_default()
}

pub(super) fn register(table: &mut Table) {
    table.k2(Action::AddAvailablePUPByTemplate, |ctx: &mut Ctx<'_>, number: i32, template: Text| {
        let name = ResRef::from_bytes(template.as_bytes()).filter(|name| !name.is_empty());
        name.is_some_and(|name| make_available_from_template(ctx.world, ctx.content, number, name))
    });
    table.k2(Action::AddAvailablePUPByObject, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        make_available(ctx.world, number, creature)
    });
    // The companion has to be in the world (K2 0x005fa890).
    table.k2(Action::AssignPUP, |ctx: &mut Ctx<'_>, number: i32, companion: i32| {
        let Some(companion) = known(ctx, companion) else { return false };
        let Some((slot, _)) = available(ctx.world, number) else { return false };
        let companion = &ctx.world.party.companions[usize::from(companion)];
        let id = if companion.available { companion.object } else { ObjectId::INVALID };
        let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) else { return false };
        creature.membership.puppet = u8::try_from(slot).ok();
        true
    });
    table.k2(Action::SpawnAvailablePUP, spawn_available);
    table.k2(Action::AddPartyPuppet, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        let slot = available(ctx.world, number).map(|(slot, _)| slot);
        slot.is_some_and(|slot| add_along(ctx.world, slot, creature))
    });
    table.k2(Action::GetPUPOwner, |ctx: &mut Ctx<'_>, puppet: ObjectId| owner(ctx.world, puppet));
    table.k2(Action::GetIsPuppet, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        membership(ctx.world, creature).is_some_and(|membership| membership.is_puppet)
    });
    table.k2(Action::SavePUPByObject, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        let slot = usize::try_from(number).ok().filter(|slot| *slot < ctx.world.party.puppets.len());
        if let (Some(slot), Some(stored)) = (slot, roster::store_by_order(ctx.world, creature)) {
            ctx.world.party.puppets[slot].stored = Some(stored);
        }
    });
}

fn spawn_available(ctx: &mut Ctx<'_>, number: i32, place: std::sync::Arc<Location>) -> ObjectId {
    let slot = available(ctx.world, number).map(|(slot, _)| slot);
    slot.map_or(ObjectId::INVALID, |slot| spawn(ctx.world, ctx.content, slot, Some(*place)))
}
