use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::script::{Ctx, Table};

/// The player's character and who travels with it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Party {
    /// The character that the player made.
    pub player: ObjectId,
    /// The creatures of the party that are in the area, the one the player controls first.
    members: Vec<ObjectId>,
    /// Whether the others stay where they are instead of following.
    pub solo: bool,
}

impl Party {
    /// The members in the area, the one the player controls first.
    pub fn members(&self) -> &[ObjectId] {
        &self.members
    }

    /// The member that the player controls.
    pub fn leader(&self) -> ObjectId {
        self.members.first().copied().unwrap_or_default()
    }

    /// Whether a creature belongs to it.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.members.contains(&id)
    }

    /// Adds a creature behind the others.
    pub fn join(&mut self, id: ObjectId) {
        if !self.contains(id) {
            self.members.push(id);
        }
    }

    /// Takes a creature out.
    pub fn leave(&mut self, id: ObjectId) {
        self.members.retain(|member| *member != id);
    }
}

pub(crate) fn register(table: &mut Table) {
    // Every PC is the one player's (K1 0x0053f1c0, 0x0053c920).
    table.add(Action::GetIsPC, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        creature == ctx.world.party.player && ctx.world.objects.contains(creature)
    });
    table.add(Action::GetFirstPC, |ctx: &mut Ctx<'_>| ctx.world.party.player);
    table.add(Action::GetNextPC, |_: &mut Ctx<'_>| ObjectId::INVALID);
    table.add(Action::GetPartyMemberCount, |ctx: &mut Ctx<'_>| ctx.world.party.members.len() as i32);
    table.add(Action::GetPartyMemberByIndex, get_party_member_by_index);
    table.add(Action::GetSoloMode, |ctx: &mut Ctx<'_>| ctx.world.party.solo);
    table.add(Action::IsObjectPartyMember, |ctx: &mut Ctx<'_>, creature: ObjectId| ctx.world.party.contains(creature));
}

/// Counts from 0. The first is the one that the player controls (K1 0x0053c870).
fn get_party_member_by_index(ctx: &mut Ctx<'_>, index: i32) -> ObjectId {
    let member = usize::try_from(index).ok().and_then(|index| ctx.world.party.members.get(index));
    member.copied().unwrap_or_default()
}
