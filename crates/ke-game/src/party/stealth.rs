//! Who hides.

use ke_frame::ObjectId;
use ke_rules::{Skill, Slot};

use crate::combat;
use crate::content::Content;
use crate::messages;
use crate::object::{Object, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// The `itemtype` in `baseitems.2da` of the units that hide those who wear them.
pub(crate) const STEALTH_UNIT: u8 = 44;

/// Whether a creature hides from others. They can notice it all the same.
pub fn is_hidden(world: &World, id: ObjectId) -> bool {
    world.objects.get(id).and_then(Object::creature).is_some_and(|creature| creature.manner.sneaks)
}

/// Whether a creature could hide: it knows how, and it wears a unit for that or does without one, as some can in K2 (K1
/// 0x00610ac0, K2 0x0077fe50).
pub fn can_hide(world: &World, content: &Content, id: ObjectId) -> bool {
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return false };
    let is_unit = |slot| {
        let item = world.objects.get(creature.goods.worn.get(slot)?)?.item()?;
        Some(content.rules()?.base_item(item.base)?.item_type == STEALTH_UNIT)
    };
    let has_unit = [Slot::Belt, Slot::CreatureHide].into_iter().any(|slot| is_unit(slot).unwrap_or(false));
    let can = by_rules(world, content, id, |it| it.can_use_skill(Skill::Stealth) && (has_unit || it.hides_by_itself()));
    !world.area.restricted && can.unwrap_or(false)
}

/// Whether the leader hides, if it could.
pub(crate) fn leader(world: &World, content: &Content) -> Option<bool> {
    let leader = world.party.leader();
    can_hide(world, content, leader).then(|| is_hidden(world, leader))
}

/// Lets a creature hide, or show itself again when it hides. Nobody hides while he fights or talks (K1 0x004f2a50, K2
/// 0x0057b940).
pub(crate) fn toggle(ctx: &mut Ctx<'_>, id: ObjectId) {
    /// The text for somebody who fights.
    const NOT_IN_A_FIGHT: u32 = 1452;
    let world = &*ctx.world;
    let knows = by_rules(world, ctx.content, id, |it| it.can_use_skill(Skill::Stealth));
    if combat::is_out(world, id) || !knows.unwrap_or(false) {
        return;
    }
    if is_hidden(world, id) {
        end(ctx.world, id);
    } else if world.objects.get(id).and_then(Object::creature).is_some_and(|creature| creature.combat.is_alert()) {
        messages::tell(ctx.world, ctx.content, id, NOT_IN_A_FIGHT, &[]);
    } else if !world.dialogue.has_part(id)
        && let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut)
    {
        creature.manner.sneaks = true;
        combat::call(ctx, id, combat::Call::Hides);
    }
}

/// The player lets the leader hide or show itself. The others have to stay behind for that (K1 0x0060f4b0).
pub(crate) fn order(ctx: &mut Ctx<'_>, hides: bool) {
    let party = &ctx.world.party;
    let (leader, is_alone) = (party.leader(), party.solo || party.members().len() == 1);
    let can_now = !hides || is_alone && can_hide(ctx.world, ctx.content, leader);
    if can_now && is_hidden(ctx.world, leader) != hides {
        toggle(ctx, leader);
    }
}

/// Ends the hiding of a creature (K1 0x0050ee50).
pub fn end(world: &mut World, id: ObjectId) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.manner.sneaks = false;
    }
}

/// Ends the hiding of everybody in the party (K1 0x00563c60).
pub fn end_all(world: &mut World) {
    for id in world.party.members().to_vec() {
        end(world, id);
    }
}
