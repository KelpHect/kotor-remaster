//! Playing somebody else than the character that the player made.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_script::{Action, Location};

use super::roster::{self, Stored};
use super::{known, puppets};
use crate::area::{self, Arrival};
use crate::item;
use crate::script::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::SwitchPlayerCharacter, switch_player_character);
}

/// Lets a companion play the part of the player's character, or with -1 the character itself again (K1 0x005667c0,
/// K2 0x005fe4b0).
///
/// Who played it until now is stored and disappears. A companion who is in the world already stays where it is, everybody else
/// appears in the place of the one before. The party is dismissed, and its creatures disappear, too.
fn switch_player_character(ctx: &mut Ctx<'_>, number: i32) -> bool {
    let next = known(ctx, number).filter(|companion| ctx.world.party.companions[usize::from(*companion)].available);
    if next.is_none() && number != -1 {
        return false;
    }
    let world = &mut *ctx.world;
    let (played, old) = (world.party.played, world.party.player);
    if played == next {
        return true;
    }
    let Some(object) = world.objects.get(old) else { return false };
    let place = Location { position: object.position(), orientation: object.orientation };

    match played {
        Some(companion) => roster::store(world, companion),
        None => world.party.own = Stored::of(&world.objects, old),
    }
    let (new, is_new) = match next {
        Some(companion) => {
            let there = world.party.companions[usize::from(companion)].object;
            let is_there = world.objects.contains(there);
            (if is_there { there } else { roster::bring(world, companion) }, !is_there)
        }
        None => (world.party.own.take().map_or(ObjectId::INVALID, |own| own.make(world)), true),
    };
    if !world.objects.contains(new) {
        return false;
    }
    if let Some(companion) = played {
        world.party.companions[usize::from(companion)].object = ObjectId::INVALID;
    }
    roster::take_out(world, old);

    world.party.members.clear();
    world.party.player = new;
    roster::enlist(world, ctx.content, new);
    item::hand_supplies_to(world, new);
    if is_new {
        world.objects.set_position(new, place.position);
        if let Some(object) = world.objects.get_mut(new) {
            object.orientation = place.orientation;
        }
        area::enter(world, new, Arrival::New);
    }
    for companion in std::mem::take(&mut world.party.joined).into_iter().rev() {
        // The original takes a member out, too, that the player is to play. The scripts of the games dismiss it before.
        if next == Some(companion) {
            continue;
        }
        let gone = ctx.world.party.companions[usize::from(companion)].object;
        if ctx.content.game() == Game::K2 {
            puppets::leave_with(ctx, gone);
            roster::store(ctx.world, companion);
        }
        ctx.world.party.companions[usize::from(companion)].object = ObjectId::INVALID;
        roster::take_out(ctx.world, gone);
    }
    ctx.world.party.played = next;
    true
}
