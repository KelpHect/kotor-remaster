use ke_frame::ObjectId;
use ke_math::Vec3;

use super::{Object, Solid};
use crate::content::Content;
use crate::door::Leaf;
use crate::movement;
use crate::world::World;

/// Where a creature stands to use an object, and how near that place it has to come.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reach {
    /// The place.
    pub place: Vec3,
    /// How near it has to come, in metres.
    pub range: f32,
}

/// How far above its feet a creature looks from, and how far above the ground it looks at a thing.
const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);

impl Reach {
    /// From where a creature can use an object (K1 0x004ee440, K2 0x00585f10).
    pub fn of(world: &World, content: &Content, creature: ObjectId, object: ObjectId) -> Option<Self> {
        let (user, object) = (world.objects.get(creature)?, world.objects.get(object)?);
        let body = content.bodies().body(user.creature()?.appearance);
        // For some kinds one has to stand exactly there, if anybody can.
        let is_precise = |table: &str, row: i32, place: Vec3| {
            flag(content, table, row, "preciseuse") && movement::can_stand(world, content, creature, place)
        };
        let near = |is_precise: bool| if is_precise { 0.1 } else { body.radius + 0.75 };
        Some(if let Some(other) = object.creature() {
            let space = content.bodies().body(other.appearance).space;
            Self { place: object.position(), range: body.space + space + 0.3 }
        } else if let Some(door) = object.door() {
            let place = place_at_door(content, object, user.position());
            let is_precise = door.lock.locked && is_precise("genericdoors", door.appearance, place);
            Self { place, range: near(is_precise) }
        } else if let Some(placeable) = object.placeable() {
            let place = place_at_placeable(content, object, user.position());
            // One bends over a large body from further away.
            let more = if placeable.contents.is_corpse { 5.0 } else { 0.0 };
            Self { place, range: near(is_precise("placeables", placeable.appearance, place)) + more }
        } else if let Some(mine) = world.area.region(object.id()).and_then(|region| region.around) {
            Self { place: mine.nearest(user.position()), range: body.radius + 0.5 }
        } else {
            Self { place: object.position(), range: body.radius }
        })
    }
}

/// Whether a creature is where it can use an object, or up to `extra` metres farther away, and sees the place (K1 0x004f6000,
/// K2 0x00585cc0).
pub(crate) fn is_there(world: &World, content: &Content, creature: ObjectId, object: ObjectId, extra: f32) -> bool {
    let Some(from) = world.objects.get(creature).map(Object::position) else { return false };
    let is_placed = |id: &ObjectId| world.objects.placed().contains(id);
    if !is_placed(&creature) || !is_placed(&object) {
        return false;
    }
    Reach::of(world, content, creature, object).is_some_and(|Reach { place, range }| {
        from.truncate().distance(place.truncate()) <= range + (extra + 0.1)
            && movement::sees(world, content, from + EYES, place + EYES, [creature, object])
    })
}

/// What a table says about a kind of door or placeable with yes or no.
pub(crate) fn flag(content: &Content, table: &str, row: i32, column: &str) -> bool {
    let number = content.table(table).and_then(|table| table.int(usize::try_from(row).ok()?, table.column(column)));
    number.is_some_and(|number| number != 0)
}

/// The nearer one of the two places from which a placeable is used (K1 0x00584c20).
fn place_at_placeable(content: &Content, object: &Object, from: Vec3) -> Vec3 {
    let Some([first, second]) = Solid::of(object, content).map(|solid| solid.use_points()) else {
        return object.position();
    };
    if second == Vec3::ZERO || from.distance_squared(second) > from.distance_squared(first) { first } else { second }
}

/// The place from which a door is used: one of the two that belong to how it stands, or to how it stands when it is shut
/// (K1 0x00589240). Only a place on the ground of the area counts. A door without any is used from where the area begins.
fn place_at_door(content: &Content, object: &Object, from: Vec3) -> Vec3 {
    let ground = content.ground();
    let is_ground = |place: Vec3| ground.is_none_or(|ground| ground.height(place.truncate()).is_some());
    let points = |leaf: Leaf| Solid::of_door(object, leaf, content).map(|solid| solid.use_points());
    let distance = |place: Vec3| from.distance_squared(place);
    let Some(door) = object.door() else { return object.position() };
    let (own, shut) = (points(door.goal()), points(Leaf::Closed).filter(|_| door.goal() != Leaf::Closed));
    if own.is_none() && shut.is_none() {
        return object.position();
    }
    let mut best = None;
    if let Some([first, second]) = own {
        if distance(first) < distance(second) && is_ground(first) {
            best = Some(first);
        } else if is_ground(second) {
            best = Some(second);
        }
    }
    if let Some([first, second]) = shut {
        let found = best.map_or(1000.0, distance);
        if distance(first) < found && is_ground(first) {
            best = Some(first);
        } else if distance(second) < found && is_ground(second) {
            best = Some(second);
        }
    }
    let best = best.unwrap_or_default().truncate();
    best.extend(ground.and_then(|ground| ground.height(best)).unwrap_or(0.0))
}
