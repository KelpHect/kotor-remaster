//! Poison: a row of `poison.2da` that takes points and abilities again and again until its time is over.

use ke_formats::TwoDa;
use ke_frame::ObjectId;
use ke_rules::{DamageTypes, Danger, Immunity, Save, SaveResult};
use ke_script::Effect;

use super::{
    Arrival, Fate, Kind, Lasting, add, apply, apply_later, at, effects_mut, for_seconds, harm, int, is_immune, lasting,
    make, part_of, remove_later, remove_one,
};
use crate::combat;
use crate::object::{Object, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// The kind of damage that poison does. Nothing protects from it.
pub(super) const POISON: DamageTypes = DamageTypes::from_bits(0x2000);

/// The visual effect of somebody who gets poisoned.
const PICTURE: i32 = 1003;

/// Where a poison keeps its numbers. The row comes first.
mod place {
    /// The day and the millisecond when it began.
    pub const BEGUN: usize = 1;
    /// The same for when it last worked.
    pub const WORKED: usize = 3;
    /// How long it goes on, and how long it pauses, in seconds.
    pub const DURATION: usize = 5;
    pub const PERIOD: usize = 6;
}

/// A creature is poisoned, unless it is already, or it withstands (K1 0x004db320).
///
/// Poison that does nothing ends a moment later.
pub(super) fn enter(ctx: &mut Ctx<'_>, id: ObjectId, effect: &mut Effect, arrival: Arrival) -> Fate {
    let Some(object) = ctx.world.objects.get(id) else { return Fate::Gone };
    let Some(creature) = object.creature() else { return Fate::Stays };
    let is_spared = object.plot || creature.condition.poison.is_some() || combat::is_out(ctx.world, id);
    if is_spared || arrival == Arrival::New && !begin(ctx, id, effect) {
        remove_later(ctx.world, effect.creator, id, effect.id);
        return Fate::Stays;
    }
    let mut picture = make(ctx.world, ObjectId::INVALID, Kind::Visual, &[PICTURE]);
    picture.objects[0] = effect.creator;
    apply(ctx, id, picture);
    if let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.condition.poison = Some(effect.id);
    }
    Fate::Stays
}

/// The poison works for the first time, unless the creature withstands.
fn begin(ctx: &mut Ctx<'_>, id: ObjectId, effect: &mut Effect) -> bool {
    let row = int(effect, 0);
    let now = ctx.world.clock.day_and_time(ctx.world.clock.now()).map(|number| number as i32);
    let note_time = |effect: &mut Effect, place: usize| [effect.ints[place], effect.ints[place + 1]] = now;
    if is_immune(ctx.world, ctx.content, id, Immunity::Poison, effect.creator) {
        return false;
    }
    note_time(effect, place::BEGUN);
    let Some(table) = ctx.content.table("poison") else { return false };
    if withstands(ctx, id, cell(table, row, "DC_SAVE"), effect.creator) {
        return false;
    }
    // The next time it works for the second time.
    effect.floats[0] = 2.0;
    hurt(ctx, id, row, effect, 1);
    note_time(effect, place::WORKED);
    let duration = cell(table, row, "DURATION");
    effect.ints[place::DURATION] = duration;
    effect.ints[place::PERIOD] = cell(table, row, "PERIOD");
    // The original means milliseconds and says seconds here. It ends the poison by itself long before that.
    *effect = for_seconds(std::mem::take(effect), duration as f32 * 1000.0);
    true
}

/// Whether a creature withstands poison with its fortitude.
fn withstands(ctx: &mut Ctx<'_>, id: ObjectId, difficulty: i32, by: ObjectId) -> bool {
    let opponent = by_rules(ctx.world, ctx.content, by, |it| it.as_opponent());
    let mut dice = ctx.world.random.effects.clone();
    let roll = by_rules(ctx.world, ctx.content, id, |creature| {
        creature.roll_save(Save::Fortitude, difficulty, Some(Danger::Poison), opponent, &mut || dice.draw() as u16)
    });
    ctx.world.random.effects = dice;
    roll.is_some_and(|roll| roll.result != SaveResult::Failed)
}

fn cell(table: &TwoDa, row: i32, column: &str) -> i32 {
    usize::try_from(row).ok().and_then(|row| table.int(row, table.column(column))).unwrap_or(0)
}

/// Lets poison work when its pause is over, and ends it when its time is (K1 0x004d1730).
pub(super) fn work(ctx: &mut Ctx<'_>, id: ObjectId, place: usize, effect: &Effect) {
    let now = ctx.world.clock.now();
    let since = |place| {
        let then = ctx.world.clock.moment([place, place + 1].map(|place| int(effect, place) as u32));
        now.since(then) as i64
    };
    if since(place::BEGUN) > 1000 * i64::from(int(effect, place::DURATION)) {
        remove_later(ctx.world, id, id, effect.id);
        return;
    }
    if since(place::WORKED) <= 1000 * i64::from(int(effect, place::PERIOD)) {
        return;
    }
    hurt(ctx, id, int(effect, 0), effect, effect.floats[0] as i32);
    let time = ctx.world.clock.day_and_time(now).map(|number| number as i32);
    if let Some(effect) = effects_mut(ctx.world, id).and_then(|effects| effects.at_mut(place)) {
        effect.floats[0] += 1.0;
        [effect.ints[place::WORKED], effect.ints[place::WORKED + 1]] = time;
    }
}

/// What poison does when it works for the `count`th time (K1 0x004ee770).
///
/// The loss of an ability grows each time and replaces the one before. It lasts as long as the poison would.
fn hurt(ctx: &mut Ctx<'_>, id: ObjectId, row: i32, poison: &Effect, count: i32) {
    let Some(table) = ctx.content.table("poison") else { return };
    let cell = |column| cell(table, row, column);
    let hit_points = cell("DAM_HP");
    if hit_points > 0 {
        let damage = lasting(harm::damage_of(poison, POISON, hit_points), Lasting::Instant);
        apply_later(ctx.world, id, damage, 0);
    }
    let force_points = cell("DAM_FP");
    if force_points > 0 {
        add(ctx, id, lasting(part_of(poison, Kind::ForcePointsLoss, &[force_points]), Lasting::Instant), Arrival::New);
    }
    let left = cell("DURATION") - cell("PERIOD") * (count - 1);
    let columns = ["DAM_STR", "DAM_DEX", "DAM_CON", "DAM_INT", "DAM_WIS", "DAM_CHR"];
    for (ability, column) in (0..).zip(columns) {
        let amount = cell(column);
        if amount <= 0 || left <= 0 {
            continue;
        }
        end_loss(ctx, id, poison.spell, ability);
        let loss = part_of(poison, Kind::AbilityDecrease, &[ability, count * amount]);
        add(ctx, id, for_seconds(loss, left as f32), Arrival::New);
    }
}

/// Ends the losses of an ability by one power, or by none. Like the original it passes over the effect behind each one that
/// it ends (K1 0x004d08d0).
fn end_loss(ctx: &mut Ctx<'_>, id: ObjectId, spell: i32, ability: i32) {
    let mut place = 0;
    while let Some(effect) = at(ctx.world, id, place) {
        if effect.spell == spell && effect.kind == Kind::AbilityDecrease as u16 && int(&effect, 0) == ability {
            remove_one(ctx, id, &effect);
        }
        place += 1;
    }
}

/// The creature is healthy again (K1 0x004db810).
pub(super) fn leave(world: &mut World, id: ObjectId, effect: &Effect) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.condition.poison = creature.condition.poison.filter(|name| *name != effect.id);
    }
}
