use ke_frame::ObjectId;
use ke_rules::{Pace, Skill};

use super::{Trap, trap_mut};
use crate::animation::{self, Animation};
use crate::faction::{FRIEND, reputation};
use crate::messages::{self, tell};
use crate::object::{Object, by_rules};
use crate::script::Ctx;
use crate::trigger::Region;
use crate::world::World;

/// Lets a creature look for mines around it. Somebody who stands still does so all the time and sees far, others now and then
/// and only what is near. What one of the party notices, all of them know (K1 0x004fa390, K2 0x0056c310).
pub(crate) fn look_out(ctx: &mut Ctx<'_>, id: ObjectId) {
    let now = ctx.world.clock.now();
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let pace = match object.animation.wanted() {
        Animation::PAUSE => Pace::Still,
        Animation::RUN => Pace::Running,
        _ => Pace::Moving,
    };
    if now.since(creature.watch.looked) < pace.interval() {
        return;
    }
    let place = object.position();
    if let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.watch.looked = now;
    }
    let near = |region: &Region| Some((region.object, region.around?.nearest(place).distance_squared(place)));
    let mines: Vec<(ObjectId, f32)> = ctx.world.area.regions.iter().filter_map(near).collect();
    if mines.is_empty() {
        return;
    }
    let Some(rules) = ctx.content.rules() else { return };
    let mut rank = None;
    for (mine, distance_squared) in mines {
        let senses = &mut ctx.world.random.senses;
        let roll = rules.traps().look(pace, &mut || senses.draw() as u16);
        let is_near = distance_squared <= pace.sight() * pace.sight();
        let Some(trap) = super::of(ctx.world, mine).filter(|_| is_near && is_new_to(ctx.world, mine, id)) else {
            continue;
        };
        let (needed, is_flagged) = (trap.detect_dc(ctx.world, ctx.content), trap.is_flagged);
        let rank = *rank.get_or_insert_with(|| {
            by_rules(ctx.world, ctx.content, id, |creature| creature.skill(Skill::Awareness, None)).unwrap_or(0)
        });
        if roll + rank < needed && !is_flagged {
            continue;
        }
        let party = ctx.world.party.members().to_vec();
        let is_in_party = party.contains(&id);
        if is_in_party && !is_flagged {
            tell_party(ctx, id, mine, [roll, rank, needed]);
        }
        if let Some(trap) = trap_mut(ctx.world, mine) {
            if is_in_party { party.into_iter().for_each(|member| trap.notice(member)) } else { trap.notice(id) }
        }
    }
}

/// Whether a creature could notice a mine that it hasn't noticed yet. It has no eye for those of its friends.
fn is_new_to(world: &World, mine: ObjectId, creature: ObjectId) -> bool {
    let (Some(object), Some(watcher)) = (world.objects.get(mine), world.objects.get(creature)) else { return false };
    let is_open = |trap: &Trap| trap.is_detectable && !trap.is_noticed_by(creature);
    object.trap().is_some_and(is_open)
        && reputation(&world.objects, &world.party, &world.factions, mine, creature) < FRIEND
        && object.faction != watcher.faction
}

/// The player reads who has noticed a mine, and by which roll (K1 0x00656d20).
fn tell_party(ctx: &mut Ctx<'_>, finder: ObjectId, mine: ObjectId, [roll, rank, needed]: [i32; 3]) {
    const NOTICED: u32 = 42_132;
    const ROLL: u32 = 42_123;
    let name = |id: ObjectId| {
        let object = ctx.world.objects.get(id);
        object.map(|object| messages::name(ctx.world, ctx.content, object)).unwrap_or_default()
    };
    let (finder, mine, leader) = (name(finder), name(mine), ctx.world.party.leader());
    let [total, roll, rank, needed] = [roll + rank, roll, rank, needed].map(|number| number.to_string());
    tell(ctx.world, ctx.content, leader, NOTICED, &[&finder, &mine, &total, &needed]);
    tell(ctx.world, ctx.content, leader, ROLL, &[&finder, &total, &roll, &rank]);
}

/// Lets the player see a mine, or not: he sees what his character has noticed, what is marked, and what his friends have laid
/// (K1 0x0058d760).
pub(crate) fn show(ctx: &mut Ctx<'_>, id: ObjectId) {
    let world = &*ctx.world;
    let (player, Some(mine)) = (world.party.leader(), world.objects.get(id)) else { return };
    let Some(trap) = mine.trap() else { return };
    let is_friendly = world.objects.get(player).is_some_and(|player| player.faction == mine.faction)
        || world.objects.contains(player)
            && reputation(&world.objects, &world.party, &world.factions, id, player) >= FRIEND;
    let is_seen = trap.is_flagged || trap.is_noticed_by(player) || is_friendly;
    let animation = if is_seen { Animation::MINE_FOUND } else { Animation::MINE_HIDDEN };
    if mine.animation.wanted() != animation {
        animation::set(ctx.world, ctx.content, id, animation, 1.0);
    }
}
