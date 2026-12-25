//! Effects that hurt, kill and bring back to life, and what a fight does to effects. The hit points themselves are the
//! business of `combat`.

use ke_frame::ObjectId;
use ke_rules::{Damage, DamageTypes, Immunity, Wear};
use ke_script::Effect;

use super::{
    Fate, Kind, Lasting, MAGICAL, NATURE, apply, at, effects_mut, int, is_immune, lasts, make, part_of, remove, sight,
};
use crate::combat::{self, Cause, Hurt};
use crate::item;
use crate::object::Object;
use crate::script::Ctx;
use crate::world::World;

/// Where an effect of damage keeps its numbers. The first places have the damage of each kind, or -1.
mod place {
    /// All of it together.
    pub const TOTAL: usize = 14;
    /// How long somebody staggers, in milliseconds.
    pub const STAGGER: usize = 16;
    /// The kinds of damage, and how good the weapon is. Protection depends on them.
    pub const TYPES: usize = 17;
    pub const POWER: usize = 18;
    /// Whether protection has already taken its part.
    pub const IS_RESOLVED: usize = 19;
}

/// The numbers of an effect that does this much damage (K1 0x00531ae0).
pub(super) fn damage_ints(types: DamageTypes, amount: i32, power: i32) -> [i32; 21] {
    let mut ints = [0; 21];
    ints[..15].fill(-1);
    if let Some(kind) = types.place() {
        ints[kind] = amount;
    }
    ints[place::TOTAL] = amount;
    ints[place::STAGGER] = 1000;
    ints[place::TYPES] = types.bits().into();
    ints[place::POWER] = power;
    ints
}

/// Damage that another effect does, such as poison.
pub(super) fn damage_of(whole: &Effect, types: DamageTypes, amount: i32) -> Effect {
    part_of(whole, Kind::Damage, &damage_ints(types, amount, 0))
}

/// Takes hit points away (K1 0x004dfa40).
pub(super) fn hurt(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    let types = DamageTypes::from_bits(int(effect, place::TYPES) as u16);
    let cause = if int(effect, place::IS_RESOLVED) != 0 { Cause::Blow } else { Cause::Other(types) };
    let hurt = Hurt { damage: Damage::new(types, int(effect, place::TOTAL)), cause };
    // Nobody is blamed a second time for poison that already works.
    let poison = ctx.world.objects.get(id).and_then(Object::creature).and_then(|creature| creature.condition.poison);
    let blamed = (poison == Some(effect.id)).then(|| ctx.world.objects.get(id).map(|object| object.harm.hostile));
    combat::damage(ctx, id, effect.creator, &hurt);
    if let (Some(blamed), Some(object)) = (blamed.flatten(), ctx.world.objects.get_mut(id)) {
        object.harm.hostile = blamed;
    }
    Fate::Gone
}

/// Damage of an attack from which nothing protects any more.
pub(crate) fn plain_damage(world: &mut World, maker: ObjectId, types: DamageTypes, amount: i32) -> Effect {
    let mut ints = damage_ints(types, amount, 0);
    (ints[place::STAGGER], ints[place::IS_RESOLVED]) = (0, 1);
    make(world, maker, Kind::Damage, &ints)
}

/// Takes away all resistances that come from an energy shield (K2 0x00595690).
pub(super) fn break_shields(ctx: &mut Ctx<'_>, id: ObjectId) -> Fate {
    /// Where a resistance says that it does.
    const IS_SHIELD: usize = 4;
    let object = ctx.world.objects.get(id);
    let resistances = object.into_iter().flat_map(|object| object.effects.of(Kind::DamageResistance));
    let shields: Vec<u64> = resistances.filter(|effect| int(effect, IS_SHIELD) == 1).map(|effect| effect.id).collect();
    for shield in shields {
        remove(ctx, id, shield);
    }
    Fate::Gone
}

/// Takes a quarter, a third or half of the hit points as damage by acid (K2 0x005957b0).
pub(super) fn burn(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    let Some(object) = ctx.world.objects.get(id).filter(|object| object.creature().is_some()) else {
        return Fate::Gone;
    };
    let rank = int(effect, 0);
    let amount = if (1..=3).contains(&rank) { object.all_hit_points() / (5 - rank) } else { 0 };
    if amount > 0 {
        let acid = plain_damage(ctx.world, effect.creator, DamageTypes::ACID, amount);
        apply(ctx, id, acid);
    }
    Fate::Gone
}

/// Kills. Some creatures are immune to powers that do (K1 0x004e0ac0).
pub(super) fn die(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    /// A body that bursts.
    const BURST: i32 = 6003;
    let Some(object) = ctx.world.objects.get(id) else { return Fate::Gone };
    let is_mortal = !object.plot && !object.immortal;
    let is_power = effect.subtype & NATURE == MAGICAL && effect.spell != -1;
    if is_mortal && is_power && is_immune(ctx.world, ctx.content, id, Immunity::Death, effect.creator) {
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.tasks.clear();
        }
        return Fate::Gone;
    }
    let was_lying = object.remains.is_lying;
    let bursts = int(effect, 0) != 0 && object.creature().is_some() && object.remains.destroyable;
    combat::kill(ctx, id, effect.creator);
    let lies = ctx.world.objects.get(id).is_some_and(|object| object.remains.is_lying);
    if bursts && lies && !was_lying && !ctx.world.party.contains(id) {
        sight::show_once(ctx, id, BURST, ObjectId::INVALID);
    }
    Fate::Gone
}

/// Brings back to life, in K2 with a share of the hit points (K1 0x004e13c0, K2 0x00599050).
pub(super) fn revive(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    combat::resurrect(ctx.world, id, int(effect, 0));
    let lives = ctx.world.objects.get(id).is_some_and(|object| !object.remains.is_lying);
    let ends = |effect: &&Effect| lives && lasts(effect, Lasting::Temporary);
    let next = |ctx: &Ctx<'_>| Some(ctx.world.objects.get(id)?.effects.of(Kind::HitPointsWhenDying).find(ends)?.id);
    while let Some(name) = next(ctx) {
        remove(ctx, id, name);
    }
    Fate::Gone
}

/// Lets protection wear out: what an attack or a power had to go through can take less from now on, and is gone when
/// nothing is left of it (K1 0x004d09e0, 0x004d0e40).
///
/// The places are those of the effects in the list that the rules got: first those of what somebody wears, then those that
/// work on him by themselves and change a number.
pub(crate) fn wear(ctx: &mut Ctx<'_>, id: ObjectId, wear: &[Wear]) {
    let Some((object, rules)) = ctx.world.objects.get(id).zip(ctx.content.rules()) else { return };
    let worn = item::wear::effects(rules, &item::wear::equipment(ctx.world, rules, id)).len();
    let known: Vec<usize> = object.effects.places_for_rules(rules).collect();
    let mut gone = Vec::new();
    for Wear { effect, left } in wear {
        let Some(place) = effect.checked_sub(worn).and_then(|own| known.get(own)).copied() else { continue };
        let Some(effect) = effects_mut(ctx.world, id).and_then(|effects| effects.at_mut(place)) else { continue };
        effect.ints[2] = *left;
        if *left == 0 {
            gone.push(effect.id);
        }
    }
    for name in gone {
        remove(ctx, id, name);
    }
}

/// Ends the effects on somebody who has died, except those that are worn or inborn, and those that `removefxondeath.2da`
/// names, whatever its own name says (K1 0x004e0ac0, 0x004df420).
pub(crate) fn end_at_death(ctx: &mut Ctx<'_>, id: ObjectId) {
    let table = ctx.content.table("removefxondeath");
    let kept: Vec<i32> = table
        .map(|table| (0..table.rows()).filter_map(|row| table.int(row, table.column("effecttype"))).collect())
        .unwrap_or_default();
    let mut place = 0;
    while let Some(effect) = at(ctx.world, id, place) {
        let stays =
            lasts(&effect, Lasting::Worn) || lasts(&effect, Lasting::Inborn) || kept.contains(&i32::from(effect.kind));
        if stays {
            place += 1;
        } else {
            remove(ctx, id, effect.id);
            place = 0;
        }
    }
}
