//! A lightsaber that flies from one enemy to the next and back.

use ke_formats::{Game, ResRef};
use ke_frame::{FlightEnd, FlightStart, Leg, ObjectId};
use ke_math::Vec3;
use ke_rules::{DamageTypes, PowerId, Slot};
use ke_script::Effect;

use super::harm::{plain_damage, wear};
use super::{Fate, Kind, Lasting, apply_later, lasting, make};
use crate::content::Content;
use crate::flight::{self, End, Throw};
use crate::object::{Creature, Object, by_rules};
use crate::script::Ctx;

/// The wound that it makes, a row of `visualeffects.2da`.
const WOUND: i32 = 6001;

/// The node that holds the weapon.
const HAND: &str = "rhand";

/// Throws the lightsaber in somebody's right hand at up to three targets, one after the other. The way there and back takes
/// as long as casting the power, and each part of it its share (K1 0x004de600, K2 0x005a8860).
pub(super) fn throw(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    let Some(thrower) = ctx.world.objects.get(id).and_then(Object::creature) else { return Fate::Gone };
    if thrower.goods.worn.get(Slot::RightWeapon).is_none() {
        return Fate::Gone;
    }
    let model = thrower.manner.hands.weapons(ctx.content).find(|held| held.node == HAND).map(|held| held.model);
    let time = cast_time(ctx.content, thrower) as f32;
    let position = |id: ObjectId| Some((id, ctx.world.objects.get(id)?.position()));
    let mut stops: Vec<(ObjectId, Vec3)> = position(id).into_iter().collect();
    stops.extend(effect.objects[..3].iter().map_while(|target| position(*target)));
    stops.push(stops[0]);
    let parts: Vec<_> = stops.windows(2).map(|part| (part[1].0, part[0].1.distance(part[1].1))).collect();
    let way: f32 = parts.iter().map(|(_, length)| length).sum();
    if way <= 0.0 {
        return Fate::Gone;
    }
    let (mut elapsed, mut legs) = (0, Vec::new());
    for (to, length) in parts {
        let millis = (time * length / way) as u32;
        elapsed += u64::from(millis);
        let node = if to == id { HAND } else { "impact" };
        let end = FlightEnd::Body(to, ResRef::new(node).unwrap_or_default());
        legs.push(Leg { to: end, millis, push: None, stops_before: 0.0 });
        if to != id {
            let damage = wound(ctx, id, to);
            apply_later(ctx.world, to, damage, elapsed);
            let mut picture = make(ctx.world, id, Kind::Visual, &[WOUND]);
            picture.objects[0] = id;
            apply_later(ctx.world, to, lasting(picture, Lasting::Instant), elapsed);
        }
    }
    if let Some(model) = model {
        let start = FlightStart::Node(ResRef::new(HAND).unwrap_or_default());
        let end = End::default();
        let throw = Throw {
            from: id,
            start,
            model,
            clip: "throwout",
            flash: None,
            legs,
            end,
            parried_by: None,
            takes_weapon: true,
        };
        flight::launch(ctx.world, throw);
    }
    Fate::Gone
}

/// How long the whole flight takes, in milliseconds. K1 forgets which of the two powers is meant; K2 asks which of the better
/// ones the thrower knows.
fn cast_time(content: &Content, thrower: &Creature) -> u32 {
    let knows_better = [162, 163].into_iter().any(|power| thrower.sheet.knows(PowerId(power)));
    let is_plain = content.game() == Game::K2 && !knows_better;
    let power = PowerId(if is_plain { 4 } else { 49 });
    content.rules().and_then(|rules| rules.power(power)).map_or(0, |power| power.cast_time)
}

/// What the lightsaber does to a target: a die for every two levels. Protection takes its part already when it is thrown.
fn wound(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId) -> Effect {
    let level = by_rules(ctx.world, ctx.content, id, |it| it.level()).unwrap_or(0);
    let rolled = if level < 2 { 0 } else { ctx.world.random.effects.dice(level / 2, 6) };
    let left = by_rules(ctx.world, ctx.content, target, |it| {
        let mut protection = it.protection();
        let left = protection.resist(rolled, DamageTypes::BLASTER);
        (protection.immune(left, DamageTypes::BLASTER), protection.wear().to_vec())
    });
    let (amount, worn) = left.unwrap_or((rolled, Vec::new()));
    wear(ctx, target, &worn);
    plain_damage(ctx.world, id, DamageTypes::BLASTER, amount)
}
