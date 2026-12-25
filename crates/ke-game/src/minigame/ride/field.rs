use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;

use super::hit::nearest_points;
use super::{RideKind, now};
use crate::content::Content;
use crate::event::Signal;
use crate::script::Ctx;
use crate::world::World;

/// The one area where a turret shoots at those who walk on the ground (K2 0x0083a5b0).
const FIELD: &str = "107per";

/// Whether something of the area itself stops a bullet on its way: a wall, or somebody who isn't of the party. Whoever is hit
/// hears of it with a user-defined event, whose number is the damage.
///
/// The original looks at the triangles of the models. Here somebody is as wide and high as the rules say, because the game
/// doesn't know more of a creature's model.
pub(super) fn meet(ctx: &mut Ctx<'_>, from: Vec3, to: Vec3, damage: i32) -> bool {
    let is_field = ctx.content.game() == Game::K2 && ctx.world.module.name.as_str() == FIELD;
    if !is_field || !now(ctx).is_some_and(|(ride, _)| ride.kind == RideKind::Turret) {
        return false;
    }
    let (world, content) = (&mut *ctx.world, ctx.content);
    if content.ground().is_some_and(|ground| ground.view_ends(from, to).is_some()) {
        return true;
    }
    let is_met = |id: &ObjectId| {
        size(world, content, *id).is_some_and(|(foot, radius, height)| {
            let (on_path, on_body) = nearest_points([from, to], [foot, foot + Vec3::Z * height]);
            on_path.distance(on_body) < radius
        })
    };
    let Some(target) = world.objects.placed().iter().copied().find(is_met) else { return false };
    world.events.signal(world.clock.now(), target, target, Signal::UserDefined(damage));
    true
}

/// Where somebody or something stands that a bullet can hit, and how wide and high it is.
fn size(world: &World, content: &Content, id: ObjectId) -> Option<(Vec3, f32, f32)> {
    let object = world.objects.get(id)?;
    if let Some(creature) = object.creature() {
        let body = content.bodies().body(creature.appearance);
        return (!world.party.contains(id)).then_some((object.position(), body.radius, body.height));
    }
    /// About the size of a box or a console.
    const THING: (f32, f32) = (0.5, 1.0);
    object.placeable().map(|_| (object.position(), THING.0, THING.1))
}
