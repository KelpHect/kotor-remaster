//! The script actions that put effects on objects, look at them and take them away.

use std::sync::Arc;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::Immunity;
use ke_script::{Action, Effect, Location};

use super::kind::script_type;
use super::{
    Effects, Kind, LASTING, Lasting, NATURE, apply, clear, for_seconds, int, is_debilitated, is_immune, is_poisoned,
    lasting, lasts, remove_later, sight, state,
};
use crate::object::{Creature, Object, ObjectType, by_rules};
use crate::script::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ApplyEffectToObject, apply_effect_to_object);
    table.add(
        Action::ApplyEffectAtLocation,
        |ctx: &mut Ctx<'_>, _: i32, effect: Arc<Effect>, to: Arc<Location>, _: f32| apply_at(ctx, &effect, to.position),
    );
    table.add(Action::PlayVisualAreaEffect, play_visual_area_effect);
    table.add(Action::GetFirstEffect, |ctx: &mut Ctx<'_>, object: ObjectId| {
        if let Some(object) = ctx.world.objects.get_mut(object) {
            object.effects.cursor = 0;
        }
        next_effect(ctx, object)
    });
    table.add(Action::GetNextEffect, |ctx: &mut Ctx<'_>, object: ObjectId| next_effect(ctx, object));
    table.add(Action::RemoveEffect, |ctx: &mut Ctx<'_>, object: ObjectId, effect: Arc<Effect>| {
        take_away(ctx, object, |other| other.id == effect.id);
    });
    // The number is the first one of an effect, such as the row of a picture (K2 0x0068f9b0).
    table.k2(Action::RemoveEffectByID, |ctx: &mut Ctx<'_>, object: ObjectId, number: i32| {
        take_away(ctx, object, |other| int(other, 0) == number);
    });
    table.k2(Action::RemoveEffectByExactMatch, remove_effect_by_exact_match);
    table.add(Action::ClearAllEffects, |ctx: &mut Ctx<'_>| clear(ctx, ctx.caller()));

    table.add(Action::GetIsEffectValid, |_: &mut Ctx<'_>, effect: Arc<Effect>| {
        effect.kind != 0 && effect.exposed && effect.subtype & LASTING <= Lasting::Inborn as u16
    });
    table.add(Action::GetEffectType, |ctx: &mut Ctx<'_>, effect: Arc<Effect>| script_type(&effect, ctx.content.game()));
    table
        .add(Action::GetEffectDurationType, |_: &mut Ctx<'_>, effect: Arc<Effect>| i32::from(effect.subtype & LASTING));
    table.add(Action::GetEffectSubType, |_: &mut Ctx<'_>, effect: Arc<Effect>| i32::from(effect.subtype & NATURE));
    table.add(Action::GetEffectCreator, |_: &mut Ctx<'_>, effect: Arc<Effect>| effect.creator);
    table.add(Action::GetEffectSpellId, |_: &mut Ctx<'_>, effect: Arc<Effect>| effect.spell);

    table.add(Action::GetHasSpellEffect, |ctx: &mut Ctx<'_>, power: i32, object: ObjectId| {
        power != -1 && has_effect_of(ctx, object, power)
    });
    // The feat of an effect is the power in the row of the feat, although nearly no feat has one (K1 0x004ce680).
    table.add(Action::GetHasFeatEffect, |ctx: &mut Ctx<'_>, feat: i32, object: ObjectId| {
        let feats = ctx.content.table("feat");
        let power = feats.and_then(|table| table.int(usize::try_from(feat).ok()?, table.column("spellid")));
        power.is_some_and(|power| has_effect_of(ctx, object, power))
    });
    table.add(Action::GetIsImmune, get_is_immune);
    table.add(Action::GetIsLinkImmune, |ctx: &mut Ctx<'_>, target: ObjectId, effect: Arc<Effect>| {
        state::is_link_immune(ctx.world, ctx.content, target, &effect)
    });
    table.add(Action::GetIsDebilitated, |ctx: &mut Ctx<'_>, creature: ObjectId| is_debilitated(ctx.world, creature));
    table.add(Action::GetIsPoisoned, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        ctx.world.objects.get(creature).is_some_and(is_poisoned)
    });
    table.add(Action::GetCurrentForcePoints, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(0, Creature::all_force_points)
    });
    table.add(Action::GetMaxForcePoints, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        by_rules(ctx.world, ctx.content, creature, |it| it.max_force_points()).unwrap_or(0)
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Creature> {
    ctx.world.objects.get(id).and_then(Object::creature)
}

/// K1 0x0052e570. The effect works at once, inside the script.
fn apply_effect_to_object(ctx: &mut Ctx<'_>, how: i32, effect: Arc<Effect>, target: ObjectId, seconds: f32) {
    let has_effects = ctx.world.objects.get(target).is_some_and(|object| can_have(object.object_type()));
    if !has_effects {
        return;
    }
    let effect = Arc::unwrap_or_clone(effect);
    let effect = match how {
        0 => lasting(effect, Lasting::Instant),
        1 => for_seconds(effect, seconds),
        _ => lasting(effect, Lasting::Permanent),
    };
    apply(ctx, target, effect);
}

/// Puts an effect on a place. Only a few kinds can be there, and how long a picture is seen is up to the picture (K1
/// 0x0050c6b0).
fn apply_at(ctx: &mut Ctx<'_>, effect: &Effect, place: Vec3) {
    match Kind::from_number(effect.kind) {
        Some(Kind::Visual) => sight::show_at(ctx.world, int(effect, 0), place),
        Some(Kind::Link) => effect.links.iter().flatten().for_each(|part| apply_at(ctx, part, place)),
        _ => {}
    }
}

/// Shows a picture at a place once (K1 0x00541280).
fn play_visual_area_effect(ctx: &mut Ctx<'_>, row: i32, place: Arc<Location>) {
    sight::show_at(ctx.world, row, place.position);
}

fn can_have(kind: ObjectType) -> bool {
    !matches!(kind, ObjectType::Module | ObjectType::Area)
}

/// The next effect that a script may see: none that belongs to another one, to an item or to the creature itself, and no
/// icon. After the last one comes an effect that isn't valid, and the search starts again (K1 0x00549180).
fn next_effect(ctx: &mut Ctx<'_>, object: ObjectId) -> Effect {
    let is_seen = |effect: &Effect| {
        effect.exposed
            && effect.kind != Kind::Icon as u16
            && (lasts(effect, Lasting::Temporary) || lasts(effect, Lasting::Permanent))
    };
    let Some(object) = ctx.world.objects.get_mut(object) else { return Effect::default() };
    let Effects { list, cursor } = &mut object.effects;
    let found = (usize::from(*cursor)..list.len()).find(|place| is_seen(&list[*place]));
    *cursor = found.map_or(0, |place| place as u16 + 1);
    found.map(|place| Effect::clone(&list[place])).unwrap_or_default()
}

/// Takes effects away. Scripts don't see them any more, but they work until the script is over (K1 0x0054ae40).
fn take_away(ctx: &mut Ctx<'_>, target: ObjectId, is_meant: impl Fn(&Effect) -> bool) {
    let Some(object) = ctx.world.objects.get_mut(target) else { return };
    let mut names = Vec::new();
    for effect in &mut object.effects.list {
        if is_meant(effect) {
            if effect.exposed {
                Arc::make_mut(effect).exposed = false;
            }
            if !names.contains(&effect.id) {
                names.push(effect.id);
            }
        }
    }
    let caller = ctx.caller();
    for name in names {
        remove_later(ctx.world, caller, target, name);
    }
}

/// The first effect of this kind with the same first two numbers (K2 0x0068fb20).
fn remove_effect_by_exact_match(ctx: &mut Ctx<'_>, target: ObjectId, effect: Arc<Effect>) {
    let is_alike = |other: &Effect| {
        other.kind == effect.kind && int(other, 0) == int(&effect, 0) && int(other, 1) == int(&effect, 1)
    };
    let Some(object) = ctx.world.objects.get_mut(target) else { return };
    let Some(found) = object.effects.list.iter_mut().find(|other| is_alike(other)) else { return };
    Arc::make_mut(found).exposed = false;
    let name = found.id;
    remove_later(ctx.world, ctx.caller(), target, name);
}

/// Whether an effect of a power works on an object, also one that scripts don't see (K1 0x004cdac0).
fn has_effect_of(ctx: &Ctx<'_>, object: ObjectId, power: i32) -> bool {
    ctx.world.objects.get(object).is_some_and(|object| object.effects.iter().any(|effect| effect.spell == power))
}

/// K1 0x00539c80, K2 0x0067fec0.
fn get_is_immune(ctx: &mut Ctx<'_>, creature: ObjectId, danger: i32, by: ObjectId) -> bool {
    let last = if ctx.content.game() == Game::K1 { 32 } else { 33 };
    let danger = Immunity::from_number(danger).filter(|_| (1..=last).contains(&danger));
    danger.is_some_and(|danger| is_immune(ctx.world, ctx.content, creature, danger, by))
}
