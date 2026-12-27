//! Who leads. The members stand in a ring: another leader turns it, and nobody changes places with a neighbour.

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_script::Action;

use super::{known, stealth};
use crate::ai::{self, Senses};
use crate::combat;
use crate::content::Content;
use crate::object::Object;
use crate::script::{Ctx, Table};
use crate::world::World;

/// The row of `ranges.2da` that says how far the leader sees and hears.
pub(super) const LEADER_RANGE: usize = 12;
/// The row for everybody else in the party, whatever their templates say.
pub(super) const MEMBER_RANGE: usize = 11;

/// Makes a member the one that the player controls. Its script for that runs at once (K1 0x00635480).
pub fn lead(ctx: &mut Ctx<'_>, id: ObjectId) {
    let members = &mut ctx.world.party.members;
    let Some(place @ 1..) = members.iter().position(|member| *member == id) else { return };
    let before = members[0];
    members.rotate_left(place);
    hand_over_senses(ctx.world, ctx.content, before, id);
    hear_of_lead(ctx, id);
}

/// Runs the script for a new leader.
pub(super) fn hear_of_lead(ctx: &mut Ctx<'_>, leader: ObjectId) {
    ctx.run(ResRef::new("k_hen_leadchng").unwrap_or_default(), leader);
}

/// Makes the next one in the ring the leader.
pub fn lead_next(ctx: &mut Ctx<'_>) {
    if let Some(next) = ctx.world.party.members.get(1).copied() {
        lead(ctx, next);
    }
}

/// Makes the player's character the leader.
pub fn lead_own(ctx: &mut Ctx<'_>) {
    lead(ctx, ctx.world.party.player);
}

/// Goes on around the ring to somebody who stands, and gives up after three who don't (K1 0x005f7960). The original means to
/// prefer the player's character there, but compares it with itself.
pub fn lead_next_living(ctx: &mut Ctx<'_>) {
    for _ in 0..3 {
        lead_next(ctx);
        let leader = ctx.world.objects.get(ctx.world.party.leader());
        if leader.is_some_and(|leader| leader.hit_points > 0) {
            return;
        }
    }
}

/// A script takes a creature out of the world: when it leads, the next one takes over, and it is nobody's creature any more
/// (K1 0x0052ff20, K2 0x00670760). Somebody of the party stays in the world all the same.
pub(crate) fn release(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.party.leader() == id {
        lead_next(ctx);
    }
    let party = &mut ctx.world.party;
    if let Some(companion) = party.companion_of(id) {
        party.companions[usize::from(companion)].object = ObjectId::INVALID;
    }
    for puppet in party.puppets.iter_mut().filter(|puppet| puppet.object == id) {
        puppet.object = ObjectId::INVALID;
    }
}

/// The new leader notices more, and knows everybody whom the old one had noticed. The old one looks around anew.
fn hand_over_senses(world: &mut World, content: &Content, from: ObjectId, to: ObjectId) {
    let Some(old) = world.objects.get_mut(from).and_then(Object::creature_mut) else { return };
    let senses = std::mem::take(&mut old.routine.senses);
    old.routine.senses = Senses::new(senses.sight, senses.hearing);
    if let Some(new) = world.objects.get_mut(to).and_then(Object::creature_mut) {
        new.routine.senses = senses;
    }
    set_range(world, content, from, MEMBER_RANGE);
    set_range(world, content, to, LEADER_RANGE);
    ai::look_around(world, content, from);
}

/// Lets a creature see and hear as far as a row of `ranges.2da` says.
pub(super) fn set_range(world: &mut World, content: &Content, id: ObjectId, row: usize) {
    let range = Senses::in_row(content, row);
    if let (Some(range), Some(creature)) = (range, world.objects.get_mut(id).and_then(Object::creature_mut)) {
        let senses = &mut creature.routine.senses;
        (senses.sight, senses.hearing) = (range.sight, range.hearing);
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::SetPartyLeader, set_party_leader);
    table.add(Action::GetSoloMode, |ctx: &mut Ctx<'_>| ctx.world.party.solo);
    table.add(Action::SetSoloMode, |ctx: &mut Ctx<'_>, solo: bool| set_solo(ctx.world, solo));
    table.k2(Action::GetPartyLeader, |ctx: &mut Ctx<'_>| ctx.world.party.leader());
    table.k2(Action::GetIsPartyLeader, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        creature.is_valid() && creature == ctx.world.party.leader()
    });
}

/// Makes a companion the leader, or with -1 the player's character, who gets up for that when it is down
/// (K1 0x00545a70).
fn set_party_leader(ctx: &mut Ctx<'_>, number: i32) -> bool {
    let party = &ctx.world.party;
    if number == -1 {
        let player = party.player;
        if combat::is_down(ctx.world, player) {
            combat::resurrect(ctx.world, player, 0);
        }
        lead_own(ctx);
        return true;
    }
    let companion = known(ctx, number).map(|companion| &party.companions[usize::from(companion)]);
    let Some(companion) = companion.filter(|companion| party.contains(companion.object)) else { return false };
    lead(ctx, companion.object);
    true
}

/// The player lets the others wait or follow again. A script hears of that, on no object (K1 0x005f2a20).
pub(crate) fn order_solo(ctx: &mut Ctx<'_>, solo: bool) {
    if ctx.world.party.solo != solo {
        set_solo(ctx.world, solo);
        ctx.run(ResRef::new("k_sup_solo").unwrap_or_default(), ObjectId::INVALID);
    }
}

/// Whether the others wait where they are. When they follow again, nobody hides any more (K1 0x00565500).
pub fn set_solo(world: &mut World, solo: bool) {
    if !solo {
        stealth::end_all(world);
    }
    world.party.solo = solo;
}
