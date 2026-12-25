//! Objects that scripts make.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_formats::objects::{Source, Utc, Uti, Utm, Utp};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_math::real::atan2;
use ke_script::{Action, Location, Text};

use super::{Object, ObjectType, template};
use crate::area::{self, Arrival};
use crate::content::Content;
use crate::item::Furnish;
use crate::movement::{self, Line};
use crate::random::Random;
use crate::script::{Ctx, Table};
use crate::trigger;
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::CreateObject, create_object);
    // The original makes one up from a table that neither game has (K1 0x00541a30).
    table.add(Action::RandomName, |_: &mut Ctx<'_>| Text::default());
}

/// Makes an object from a template (K1 0x0052f820, K2 0x0066f990). The area doesn't hear of it.
///
/// The original makes waypoints, too, but gives nothing back, so that no script has a use for them. A script can ask for an
/// effect with which a creature appears; that is left out here.
fn create_object(ctx: &mut Ctx<'_>, kind: i32, template: Text, place: Arc<Location>, _: bool) -> Option<ObjectId> {
    const CREATURE: i32 = ObjectType::Creature.bit();
    const ITEM: i32 = ObjectType::Item.bit();
    const PLACEABLE: i32 = ObjectType::Placeable.bit();
    const STORE: i32 = ObjectType::Store.bit();
    let (world, content) = (&mut *ctx.world, ctx.content);
    let name = ResRef::from_bytes(template.as_bytes())?;
    let id = match kind {
        CREATURE => make::<Utc>(world, content, name, |from, random| template::creature(from, content, random)),
        ITEM => make::<Uti>(world, content, name, |from, _| Some(template::item(from, content))),
        STORE => make::<Utm>(world, content, name, |from, _| Some(template::store(from, content))),
        PLACEABLE => make::<Utp>(world, content, name, |from, _| Some(template::placeable(from, content))),
        _ => None,
    }?;
    let object = world.objects.get_mut(id)?;
    object.orientation = place.orientation;
    if let Some(placeable) = object.placeable_mut() {
        placeable.bearing = atan2((-place.orientation.x).into(), place.orientation.y.into()) as f32;
    }
    let position = if kind == CREATURE { room(world, content, id, place.position) } else { place.position };
    world.objects.set_position(id, position);
    area::enter(world, id, Arrival::Quiet);
    if kind == CREATURE {
        trigger::jump(world, id, position);
    }
    Some(id)
}

/// Makes an object with everything that belongs to it.
fn make<T: Furnish>(
    world: &mut World,
    content: &Content,
    name: ResRef,
    read: impl FnOnce(&T, &mut Random) -> Option<Object>,
) -> Option<ObjectId> {
    let source = Source::Template(name);
    let from = content.source(&source)?;
    let mut object = read(from, &mut world.random.turns)?;
    object.template = name;
    let id = world.add(object);
    from.furnish(world, content, id);
    Some(id)
}

/// The place on the floor nearest to a point where there is room for a creature, or that point.
fn room(world: &World, content: &Content, id: ObjectId, point: Vec3) -> Vec3 {
    /// How far away that may be, in metres.
    const REACH: f32 = 20.0;
    let place = movement::safe_place(world, content, id, point, REACH, Line::Free).unwrap_or(point);
    let height = content.ground().and_then(|ground| ground.height(place.truncate())).unwrap_or(0.0);
    place.truncate().extend(height)
}
