//! Hit points and Force points that come, go or are lent.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_rules::{EffectKind, Pool, Respite};
use ke_script::Effect;

use super::numbers::FORCE_POINTS;
use super::{Fate, Kind, Lasting, apply, apply_later, at, effects_mut, int, lasting, lasts, make, remove};
use crate::combat;
use crate::content::Content;
use crate::object::{Creature, Object, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// Notes when the points come back for the first time (K1 0x004db2c0).
pub(super) fn start_regeneration(world: &World, effect: &mut Effect) -> Fate {
    [effect.ints[2], effect.ints[3]] = world.clock.day_and_time(world.clock.now()).map(|number| number as i32);
    Fate::Stays
}

/// The same for everything on somebody who has come to another module (K1 0x004d1be0).
pub(crate) fn come_along(world: &mut World, id: ObjectId) {
    let time = world.clock.day_and_time(world.clock.now()).map(|number| number as i32);
    let Some(effects) = effects_mut(world, id) else { return };
    for place in 0..effects.list.len() {
        if effects.list[place].kind == Kind::Regenerate as u16
            && let Some(effect) = effects.at_mut(place)
        {
            [effect.ints[2], effect.ints[3]] = time;
        }
    }
}

/// Gives points back when it is time, unless the creature has all of them, and says whether it did (K1 0x004d1730).
pub(super) fn regenerate(ctx: &mut Ctx<'_>, id: ObjectId, place: usize, effect: &Effect) -> bool {
    let now = ctx.world.clock.now();
    let last = ctx.world.clock.moment([2, 3].map(|place| int(effect, place) as u32));
    let interval = int(effect, 1);
    let Some(object) = ctx.world.objects.get(id) else { return false };
    let is_whole = if int(effect, 4) == FORCE_POINTS {
        let most = by_rules(ctx.world, ctx.content, id, |it| it.max_force_points()).unwrap_or(0);
        object.creature().is_none_or(|creature| creature.force_points >= most)
    } else {
        object.hit_points >= object.max_hit_points
    };
    let is_early = interval < 0 || now.since(last) <= interval as u64;
    if is_whole || is_early || combat::is_out(ctx.world, id) {
        return false;
    }
    let points = make(ctx.world, effect.creator, Kind::Heal, &[int(effect, 0), int(effect, 4)]);
    apply(ctx, id, points);
    let time = ctx.world.clock.day_and_time(now).map(|number| number as i32);
    if let Some(effect) = effects_mut(ctx.world, id).and_then(|effects| effects.at_mut(place)) {
        [effect.ints[2], effect.ints[3]] = time;
    }
    true
}

/// Gives hit points or Force points back, as many as there is room for (K1 0x004e0750).
pub(super) fn heal(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    if int(effect, 1) == FORCE_POINTS {
        return gain_force_points(ctx, id, effect);
    }
    if combat::is_out(ctx.world, id) {
        return Fate::Gone;
    }
    combat::heal(ctx, id, int(effect, 0));
    // Wounds that would have bled for a time are closed.
    let bleeds = |effect: &&Effect| lasts(effect, Lasting::Temporary);
    let wound = |ctx: &Ctx<'_>| Some(ctx.world.objects.get(id)?.effects.of(Kind::Wounding).find(bleeds)?.id);
    while let Some(name) = wound(ctx) {
        remove(ctx, id, name);
    }
    Fate::Gone
}

/// Gives a member of the party back what comes back by itself in so many milliseconds: whole points, as soon as there are
/// some (K1 0x004fe210, K2 0x0056a230, 0x0056a800).
pub(crate) fn recover(ctx: &mut Ctx<'_>, id: ObjectId, elapsed: i32) {
    if elapsed <= 0 || !ctx.world.party.contains(id) || combat::is_out(ctx.world, id) {
        return;
    }
    let alert = combat::state(&ctx.world.objects, id).and_then(|state| state.alert);
    let Some(creature) = ctx.world.objects.get(id).and_then(Object::creature) else { return };
    let respite = Respite {
        is_fighting: alert.is_some_and(|alert| alert.is_involved),
        extra_force_points: creature.condition.lent_force_points,
    };
    let rules = by_rules(ctx.world, ctx.content, id, |it| {
        ([Pool::HitPoints, Pool::ForcePoints].map(|pool| it.recovery(pool, &respite)), it.max_force_points())
    });
    let Some((rates, most_force)) = rules else { return };
    let [hit_points, force_points] =
        rates.map(|rate| (f64::from(elapsed) * f64::from(0.001_f32) * f64::from(rate)) as f32);
    let is_k2 = ctx.content.game() == Game::K2;
    let is_healing_off = is_k2 && ctx.world.effects.is_healing_off;
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let (now, most) = (object.hit_points, object.max_hit_points);
    let mut healed = None;
    let Some(creature) = object.creature_mut() else { return };
    if !is_k2 || now != most && !is_healing_off {
        healed = Some(now + whole_points(&mut creature.condition.due_hit_points, hit_points));
    }
    if most_force > 0 {
        // Lent points become the creature's own thereby, and it still has them.
        let force_points = whole_points(&mut creature.condition.due_force_points, force_points);
        creature.force_points =
            (creature.all_force_points() + force_points).min(most_force + respite.extra_force_points);
    }
    if let Some(healed) = healed {
        // In K2 they can also go away, but the last one stays.
        set_hit_points(object, if is_k2 { healed.min(most).max(1) } else { healed.min(most) });
    }
}

/// Adds a part of a point to what there is of it, and takes the whole ones out (K1 0x005a5c70).
fn whole_points(due: &mut f32, more: f32) -> i32 {
    *due += more;
    let whole = due.floor();
    *due -= whole;
    whole as i32
}

/// Sets the hit points. An object that always keeps one keeps it (K1 0x004cc280).
pub(super) fn set_hit_points(object: &mut Object, points: i32) {
    object.hit_points = if object.immortal { points.max(1) } else { points };
}

/// Hit points on top of a creature's own (K1 0x004d92d0).
pub(super) fn lend_hit_points(world: &mut World, id: ObjectId, effect: &Effect) -> Fate {
    if let Some(creature) = creature_mut(world, id) {
        creature.condition.lent_hit_points += int(effect, 0);
    }
    Fate::Stays
}

/// Takes them back, which can kill a creature that lived on them alone (K1 0x004d9320).
pub(super) fn take_back_hit_points(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) {
    let was_out = combat::is_out(ctx.world, id);
    let Some(creature) = creature_mut(ctx.world, id) else { return };
    let condition = &mut creature.condition;
    condition.lent_hit_points = (condition.lent_hit_points - int(effect, 0)).max(0);
    if !was_out && combat::is_out(ctx.world, id) {
        super::sight::bleed(ctx, id);
        let death = make(ctx.world, ObjectId::INVALID, Kind::Death, &[0, 1]);
        apply(ctx, id, death);
    }
}

/// Lets hit points that effects have lent take damage before the creature's own do, and gives back what is left of it
/// (K1 0x004f3830).
///
/// The original forgets the effect behind each one that is used up: it stays, but its points are lost.
pub(crate) fn absorb(ctx: &mut Ctx<'_>, id: ObjectId, damage: i32) -> i32 {
    let is_lent = ctx
        .world
        .objects
        .get(id)
        .and_then(Object::creature)
        .is_some_and(|creature| creature.condition.lent_hit_points > 0);
    if !is_lent {
        return damage;
    }
    let (mut damage, mut left, mut place) = (damage, 0, 0);
    while let Some(effect) = at(ctx.world, id, place) {
        place += 1;
        if effect.kind != Kind::LentHitPoints as u16 {
            continue;
        }
        let points = int(&effect, 0);
        if points <= damage {
            damage -= points;
            remove(ctx, id, effect.id);
            continue;
        }
        left += points - damage;
        if let Some(effect) = effects_mut(ctx.world, id).and_then(|effects| effects.at_mut(place - 1)) {
            effect.ints[0] = points - damage;
        }
        damage = 0;
    }
    if let Some(creature) = creature_mut(ctx.world, id) {
        creature.condition.lent_hit_points = left;
    }
    damage
}

/// Force points on top of a creature's own (K1 0x004dde40).
pub(super) fn lend_force_points(world: &mut World, id: ObjectId, effect: &Effect) -> Fate {
    if let Some(creature) = creature_mut(world, id) {
        creature.condition.lent_force_points += int(effect, 0);
    }
    Fate::Stays
}

/// Takes them back, all of them, although powers may have used some up. A creature can owe Force points then (K1
/// 0x004dde80).
pub(super) fn take_back_force_points(world: &mut World, id: ObjectId, effect: &Effect) {
    if let Some(creature) = creature_mut(world, id) {
        creature.condition.lent_force_points -= int(effect, 0);
    }
}

/// Takes Force points away (K1 0x004ddec0, 0x004de4d0). Lent ones become the creature's own thereby, and it still has them.
pub(super) fn lose_force_points(world: &mut World, id: ObjectId, effect: &Effect) -> Fate {
    if let Some(creature) = creature_mut(world, id) {
        creature.force_points = (creature.all_force_points() - int(effect, 0)).max(0);
    }
    Fate::Gone
}

/// Gives Force points back (K1 0x004de540, 0x004e0750). Lent ones become the creature's own thereby, and it still has them.
pub(super) fn gain_force_points(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    let most = by_rules(ctx.world, ctx.content, id, |it| it.max_force_points());
    if let (Some(creature), Some(most)) = (creature_mut(ctx.world, id), most) {
        creature.force_points = (creature.all_force_points() + int(effect, 0)).min(most);
    }
    Fate::Gone
}

/// Makes a change to a creature that can change its abilities, such as putting on an item. Its points now move along with
/// the most that it can have, and that can kill it (K1 0x004ffaf0).
pub fn moving_points(world: &mut World, content: &Content, id: ObjectId, change: impl FnOnce(&mut World)) {
    let before = Limits::of(world, content, id);
    change(world);
    move_points(world, content, id, ObjectId::INVALID, before);
}

/// The same for a change that is somebody's doing.
pub(super) fn moving_points_by(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, change: impl FnOnce(&mut Ctx<'_>)) {
    let before = Limits::of(ctx.world, ctx.content, id);
    change(ctx);
    move_points(ctx.world, ctx.content, id, by, before);
}

fn move_points(world: &mut World, content: &Content, id: ObjectId, by: ObjectId, before: Option<Limits>) {
    let (Some(before), Some(after)) = (before, Limits::of(world, content, id)) else { return };
    let most = by_rules(world, content, id, |it| it.max_hit_points());
    let Some(object) = world.objects.get_mut(id) else { return };
    object.max_hit_points = most.unwrap_or(object.max_hit_points);
    set_hit_points(object, object.hit_points + after.hit_points - before.hit_points);
    if let Some(creature) = object.creature_mut() {
        creature.force_points += after.force_points - before.force_points;
    }
    if !before.is_out && combat::is_out(world, id) {
        let death = make(world, by, Kind::Death, &[0, 1]);
        apply_later(world, id, lasting(death, Lasting::Instant), 0);
    }
}

/// The most points that a creature can have by its abilities. What feats and other effects add moves no points.
struct Limits {
    hit_points: i32,
    force_points: i32,
    is_out: bool,
}

impl Limits {
    fn of(world: &World, content: &Content, id: ObjectId) -> Option<Self> {
        let is_out = combat::is_out(world, id);
        by_rules(world, content, id, |creature| {
            let changes_ability = |effect: &&ke_rules::Effect| matches!(effect.kind, EffectKind::Ability { .. });
            let effects: Vec<_> = creature.effects.iter().filter(changes_ability).cloned().collect();
            let creature = ke_rules::Creature { effects: &effects, ..*creature };
            Self { hit_points: creature.max_hit_points(), force_points: creature.max_force_points(), is_out }
        })
    }
}

fn creature_mut(world: &mut World, id: ObjectId) -> Option<&mut Creature> {
    world.objects.get_mut(id).and_then(Object::creature_mut)
}
