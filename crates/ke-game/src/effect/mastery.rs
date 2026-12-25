//! What creatures gain by being as light or as dark as one can be.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_rules::{EffectKind, WeaponPlace};
use ke_script::Effect;

use super::numbers::ALL_RACES;
use super::points::{self, set_hit_points};
use super::{Arrival, Fate, Kind, Lasting, add, effects_mut, lasting, make, part_of};
use crate::content::Content;
use crate::object::{Object, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// The row of `iprp_damagecost.2da` with the damage that dark guardians add to their blows.
const DARK_BLOW: i32 = 8;

/// Gives a creature what its alignment has in store for it, and takes back what it had from that before. This comes after
/// everything that moves it, and when it gets a new class (K1 0x00501d90, K2 0x0058b7f0).
pub(crate) fn settle(world: &mut World, content: &Content, id: ObjectId) {
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return };
    let kind = match creature.sheet.alignment.value() {
        100 => Some(Kind::PureLight),
        0 => Some(Kind::PureDark),
        _ => None,
    };
    if [Kind::PureLight, Kind::PureDark].iter().any(|kind| has(world, id, *kind)) {
        points::moving_points(world, content, id, |world| {
            let Some(effects) = effects_mut(world, id) else { return };
            let is_whole =
                |effect: &&Effect| [Kind::PureLight, Kind::PureDark].iter().any(|it| effect.kind == *it as u16);
            let names: Vec<u64> = effects.iter().filter(is_whole).map(|effect| effect.id).collect();
            effects.list.retain(|effect| !names.contains(&effect.id));
        });
    }
    let Some(kind) = kind else { return };
    let mut whole = Effect { spell: -1, ..lasting(make(world, id, kind, &[]), Lasting::Inborn) };
    let mut effects = parts(world, content, id, &mut whole);
    effects.push(whole);
    let before = by_rules(world, content, id, |it| (it.max_hit_points(), it.max_force_points())).unwrap_or_default();
    points::moving_points(world, content, id, |world| {
        let Some(own) = effects_mut(world, id) else { return };
        effects.into_iter().for_each(|effect| own.insert(Effect { skip_on_load: !effect.exposed, ..effect }));
    });
    // The abilities have moved them already, so there can be more than the most for a moment.
    let gain = by_rules(world, content, id, |it| it.mastery_points(before));
    let Some(object) = world.objects.get_mut(id) else { return };
    let (hit_points, force_points) = gain.unwrap_or_default();
    set_hit_points(object, object.hit_points + hit_points);
    if let Some(creature) = object.creature_mut() {
        creature.force_points += force_points;
    }
}

fn has(world: &World, id: ObjectId, kind: Kind) -> bool {
    world.objects.get(id).is_some_and(|object| object.effects.has(kind))
}

/// A mastery comes back from a save of the original without its parts.
pub(super) fn enter(ctx: &mut Ctx<'_>, id: ObjectId, whole: &mut Effect, arrival: Arrival) -> Fate {
    for part in parts(ctx.world, ctx.content, id, whole) {
        add(ctx, id, part, arrival);
    }
    Fate::Stays
}

/// What a mastery consists of: what the rules give, and its mark beside the portrait (K1 0x004dee90, 0x004df160, K2
/// 0x005a9730, 0x005a9ba0). The Force points that it adds to the most that somebody can have are its own first number.
fn parts(world: &World, content: &Content, id: ObjectId, whole: &mut Effect) -> Vec<Effect> {
    let gains = by_rules(world, content, id, |it| it.mastery()).unwrap_or_default();
    let icon = match (whole.kind == Kind::PureLight as u16, content.game()) {
        (true, _) => 60,
        (false, Game::K1) => 61,
        (false, Game::K2) => 62,
    };
    let mut parts = Vec::new();
    for gain in gains {
        match gain {
            EffectKind::Ability { ability, amount, .. } => {
                parts.push(part_of(whole, Kind::AbilityIncrease, &[ability as i32, amount]));
            }
            EffectKind::Damage { types, weapon, .. } => {
                let hand = if weapon == Some(WeaponPlace::OffHand) { 2 } else { 1 };
                let ints = [DARK_BLOW, i32::from(types.bits()), ALL_RACES, 0, 0, hand];
                parts.push(part_of(whole, Kind::DamageIncrease, &ints));
            }
            EffectKind::Immunity { to, .. } => {
                parts.push(part_of(whole, Kind::Immunity, &[to as i32, ALL_RACES]));
            }
            EffectKind::MaxForcePoints(points) => super::set_ints(whole, &[points]),
            _ => {}
        }
    }
    parts.push(part_of(whole, Kind::Icon, &[icon]));
    parts
}
