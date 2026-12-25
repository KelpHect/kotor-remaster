//! What becomes of the companions when the party goes to another module.

use ke_frame::ObjectId;
use ke_math::Vec3;

use super::lead::{self, LEADER_RANGE};
use super::{puppets, roster, stealth};
use crate::content::Content;
use crate::object::Object;
use crate::world::World;

/// Stores every companion who is in the world, and takes those of the party out of it. The player's character leads again and
/// is alone then (K1 0x00565530, 0x005639c0).
///
/// Who only stands in the area stays with it, as a creature like any other: when the party comes back to a module that the
/// game keeps, it is still there (K1 0x00507680).
pub(crate) fn leave_module(world: &mut World) {
    let player = world.party.player;
    for companion in 0..world.party.companions.len() as u8 {
        let id = world.party.companions[usize::from(companion)].object;
        if let Some(object) = world.objects.get_mut(id) {
            object.tasks.clear();
        }
        roster::store(world, companion);
        world.party.companions[usize::from(companion)].object = ObjectId::INVALID;
    }
    for member in std::mem::take(&mut world.party.members) {
        if member != player {
            // The area doesn't hear of it.
            world.objects.unplace(member);
            roster::take_out(world, member);
        }
    }
    if world.objects.contains(player) {
        world.party.join(player);
    }
    puppets::leave_module(world);
}

/// Makes the companions of the party anew, behind everything that is in the new area. They stand where they were in the old
/// one until the player arrives (K1 0x00565760, K2 0x005f9220).
pub(crate) fn enter_module(world: &mut World, content: &Content) {
    let party = &mut world.party;
    if let Some(played) = party.played {
        party.companions[usize::from(played)].object = party.player;
    }
    lead::set_range(world, content, world.party.player, LEADER_RANGE);
    for companion in world.party.joined.clone() {
        let id = roster::spawn(world, content, companion, None);
        if world.objects.get(id).and_then(Object::creature).is_some() {
            roster::enlist(world, content, id);
        }
    }
    puppets::enter_module(world, content);
}

/// Puts the companions beside the player's character, who has arrived. Nobody hides, and nobody stays behind any more
/// (K1 0x00565b00).
pub(crate) fn gather(world: &mut World, place: Vec3, direction: Vec3) {
    let others = world.party.members().iter().copied().filter(|member| *member != world.party.player);
    for id in others.collect::<Vec<_>>() {
        world.objects.set_position(id, place);
        if let Some(object) = world.objects.get_mut(id) {
            object.orientation = direction;
        }
    }
    stealth::end_all(world);
    world.party.solo = false;
}
