use ke_formats::{Game, ResRef};
use ke_frame::{EffectLook, EffectTarget, ObjectId, Sound, SoundEvent, SoundGroup};

use super::Animation;
use super::body::Body;
use super::state::Moment;
use crate::combat::{self, Call};
use crate::effect;
use crate::object::Object;
use crate::script::Ctx;

/// Bends the picture behind somebody who hides.
const VEIL: EffectLook = EffectLook::Program(8000);
/// Shows for a moment how that ends.
const LIFTED: EffectLook = EffectLook::Program(8001);

/// Whether the picture of an object doesn't hide yet although the object does, or the other way round.
pub(super) fn is_outdated(object: &Object) -> bool {
    object.creature().is_some_and(|creature| creature.manner.is_veiled != creature.manner.sneaks)
}

/// Lets the picture of a creature hide as the creature does (K1 0x00613930, 0x006655e0, K2 0x0076d9e0).
pub(super) fn follow(ctx: &mut Ctx<'_>, id: ObjectId, now: Moment) {
    let Some(object) = ctx.world.objects.get_mut(id).filter(|object| is_outdated(object)) else { return };
    let place = object.position();
    let Some(creature) = object.creature_mut() else { return };
    let hides = creature.manner.sneaks;
    creature.manner.is_veiled = hides;
    // Nobody reaches for the belt when a conversation or the area ends it, and nobody does in K2.
    let is_quiet = ctx.world.dialogue.talk().is_some() || ctx.world.area.restricted;
    if !is_quiet
        && ctx.content.game() == Game::K1
        && let Some(body) = Body::of(object, ctx.content)
    {
        object.animation.once(Animation::EQUIP, now, &body);
    }
    if ctx.world.party.leader() == id
        && let Some(name) = ResRef::new("sdr_invisible")
    {
        let sound =
            Sound { name, group: SoundGroup::Interface, place: Some(place), volume: 127, reach: None, variance: None };
        ctx.output.sounds.push(SoundEvent::Play(sound));
    }
    if hides {
        combat::call(ctx, id, Call::Hides);
        effect::keep_showing(ctx.world, VEIL, EffectTarget::Object(id));
    } else {
        effect::stop_showing(ctx.world, &VEIL, EffectTarget::Object(id));
        effect::flash(ctx.world, LIFTED, EffectTarget::Object(id));
    }
}
