//! What becomes of the companions when the party goes to another module.

use ke_frame::ObjectId;

use super::lead::{self, LEADER_RANGE};
use super::{Party, puppets, roster, stealth};
use crate::content::Content;
use crate::movement;
use crate::object::Object;
use crate::script::Ctx;
use crate::world::World;

/// Stores every companion who is in the world, and takes those of the party out of it. The player's character leads again and
/// is alone then (K1 0x00565530, 0x005639c0).
///
/// Who only stands in the area stays with it, as a creature like any other: when the party comes back to a module that the
/// game keeps, it is still there (K1 0x00507680).
pub(crate) fn leave_module(world: &mut World) {
    movement::forget_trail(world);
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

/// Lets everybody follow the leader, now that the party is there. The companions of a loaded game are there before the player,
/// who then takes the lead from them and hears of it (K1 0x006364c0, 0x00635480).
pub(crate) fn arrive(ctx: &mut Ctx<'_>) {
    let Party { members, player, .. } = &ctx.world.party;
    let (player, leader) = (*player, ctx.world.party.leader());
    let followers: Vec<_> = members.iter().copied().filter(|member| *member != leader).collect();
    if ctx.world.campaign.is_loaded && leader == player && !followers.is_empty() {
        lead::hear_of_lead(ctx, player);
    }
    for member in followers {
        roster::follow_leader(ctx.world, member);
    }
}

/// Puts the companions beside the player's character, who has arrived. Nobody hides, and nobody stays behind any more
/// (K1 0x00565b00).
pub(crate) fn gather(world: &mut World, content: &Content) {
    movement::arrive(world, content);
    puppets::gather(world, content);
    stealth::end_all(world);
    world.party.solo = false;
}
