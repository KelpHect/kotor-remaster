//! Experience for going through an area without being seen.

use ke_formats::area::{Are, AreaProperties};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use super::Senses;
use crate::growth;
use crate::object::Object;
use crate::party::summary::{self, News};
use crate::script::{Ctx, Table};
use crate::world::World;

/// How long after somebody has seen the leader the party loses experience for that, in milliseconds (K1 0x00502ac0).
const GRACE: u64 = 6000;

/// The experience that waits in an area for a party that stays unseen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "UnseenReward")]
pub struct Reward {
    /// Whether there is any to get or to lose.
    pub is_open: bool,
    /// The most that there can be.
    pub most: u32,
    /// What there is now.
    pub left: u32,
    /// What is lost every time that somebody sees the leader.
    pub loss: u32,
}

impl Reward {
    /// What an area says about it. The list of its objects can say something else (K1 0x00507490).
    pub(crate) fn read(area: &Are, properties: &AreaProperties) -> Self {
        Self {
            is_open: properties.stealth_enabled.unwrap_or(area.stealth.is_enabled),
            most: properties.stealth_max.unwrap_or(area.stealth.max),
            left: properties.stealth_current.unwrap_or(area.stealth.current),
            loss: properties.stealth_loss.unwrap_or(area.stealth.loss),
        }
    }
}

/// A creature sees the leader of the party. It takes a while until that has a price.
pub(super) fn see(senses: &mut Senses) {
    senses.alarm = Some(GRACE);
}

/// A creature that has seen the leader attacks him, which has its price at once (K1 0x005bba80).
pub(crate) fn attack(world: &mut World, id: ObjectId, target: ObjectId) {
    if (world.party.leader() == target || world.party.player == target)
        && let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut)
        && let Some(alarm) = &mut creature.routine.senses.alarm
    {
        *alarm = 0;
    }
}

/// Lets time pass for a creature that has seen the leader. This is the last thing in its turn (K1 0x004fe210).
pub(super) fn pass_time(world: &mut World, id: ObjectId, millis: u64) {
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let alarm = &mut creature.routine.senses.alarm;
    let reward = &mut world.area.reward;
    match alarm.take().filter(|_| reward.is_open) {
        Some(left) if left > millis => *alarm = Some(left - millis),
        Some(_) => reward.left = reward.left.saturating_sub(reward.loss),
        None => {}
    }
}

/// The party gets what is left, and there is no more in this area (K1 0x00508770).
fn award(ctx: &mut Ctx<'_>, creature: ObjectId) {
    let world = &mut *ctx.world;
    let reward = world.area.reward;
    let is_creature = world.objects.get(creature).is_some_and(|object| object.creature().is_some());
    if is_creature && reward.is_open && reward.left > 0 {
        (world.area.reward.left, world.area.reward.is_open) = (0, false);
        growth::distribute(world, ctx.content, reward.left as i32);
        summary::note(world, News::StealthExperience(reward.left as i32));
    }
}

pub(super) fn register(table: &mut Table) {
    table.add(Action::GetStealthXPEnabled, |ctx: &mut Ctx<'_>| ctx.world.area.reward.is_open);
    table.add(Action::SetStealthXPEnabled, |ctx: &mut Ctx<'_>, is_open: bool| ctx.world.area.reward.is_open = is_open);
    table.add(Action::GetMaxStealthXP, |ctx: &mut Ctx<'_>| ctx.world.area.reward.most as i32);
    table.add(Action::SetMaxStealthXP, |ctx: &mut Ctx<'_>, most: i32| {
        let reward = &mut ctx.world.area.reward;
        (reward.most, reward.left) = (most as u32, reward.left.min(most as u32));
    });
    table.add(Action::GetCurrentStealthXP, |ctx: &mut Ctx<'_>| ctx.world.area.reward.left as i32);
    table.add(Action::SetCurrentStealthXP, |ctx: &mut Ctx<'_>, left: i32| {
        let reward = &mut ctx.world.area.reward;
        reward.left = reward.most.min(left as u32);
    });
    table.add(Action::GetStealthXPDecrement, |ctx: &mut Ctx<'_>| ctx.world.area.reward.loss as i32);
    table.add(Action::SetStealthXPDecrement, |ctx: &mut Ctx<'_>, loss: i32| {
        ctx.world.area.reward.loss = loss as u32;
    });
    table.add(Action::AwardStealthXP, award);
}
