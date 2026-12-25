//! The leap to somebody that the Force makes possible.

use ke_frame::ObjectId;
use ke_script::Effect;

use super::{Fate, Kind, Lasting, apply_later, lasting, make, sight};
use crate::combat;
use crate::movement;
use crate::object::Object;
use crate::script::Ctx;

/// Somebody gets ready to leap, and does so a moment later (K1 0x004ddf40, K2 0x005a7610).
pub(super) fn prepare(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    /// How long it takes until he leaves the ground, in milliseconds.
    const READY: u64 = 300;
    /// A row of `visualeffects.2da`.
    const PICTURE: i32 = 1002;
    let target = effect.objects[0];
    let is_creature = |id| ctx.world.objects.get(id).is_some_and(|object: &Object| object.creature().is_some());
    if !is_creature(id) || !is_creature(target) {
        return Fate::Gone;
    }
    combat::face(ctx.world, id, target);
    let mut leap = make(ctx.world, effect.creator, Kind::Landing, &[]);
    leap.objects[0] = target;
    apply_later(ctx.world, id, lasting(leap, Lasting::Instant), READY);
    sight::show_once(ctx, id, PICTURE, ObjectId::INVALID);
    Fate::Gone
}

/// He leaps, and lands as far from the other one as he stands to strike. Where nobody can stand he lands in the place of the
/// other one, who is thrown back by as much (K1 0x004de0a0).
pub(super) fn leap(ctx: &mut Ctx<'_>, id: ObjectId, effect: &Effect) -> Fate {
    let target = effect.objects[0];
    let (Some(me), Some(them)) = (ctx.world.objects.get(id), ctx.world.objects.get(target)) else { return Fate::Gone };
    let (from, to) = (me.position(), them.position());
    let distance = combat::striking_distance(ctx.world, ctx.content, me, them);
    let way = (to - from).normalize_or_zero() * distance;
    combat::face(ctx.world, id, target);
    let place = to - way;
    if movement::can_stand(ctx.world, ctx.content, id, place) {
        movement::leap(ctx.world, ctx.content, id, place);
    } else {
        movement::leap(ctx.world, ctx.content, target, to + way);
        movement::leap(ctx.world, ctx.content, id, to);
    }
    Fate::Gone
}
