//! Script actions that look at objects: tags, places, distances, lists and variables.

use std::sync::Arc;

use ke_formats::gff::Gender;
use ke_frame::ObjectId;
use ke_math::{Vec3, real};
use ke_script::{Action, Location, Text};

use super::{Object, ObjectType, Origin, Remains, direction};
use crate::area;
use crate::module;
use crate::script::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetIsObjectValid, get_is_object_valid);
    table.add(Action::GetObjectType, get_object_type);
    table.add(Action::GetTag, get_tag);
    table.add(Action::ObjectToString, object_to_string);
    table.add(Action::GetObjectByTag, get_object_by_tag);
    table.add(Action::GetWaypointByTag, get_waypoint_by_tag);
    table.add(Action::GetFirstObjectInArea, get_first_object_in_area);
    table.add(Action::GetNextObjectInArea, get_next_object_in_area);
    table.add(Action::GetNearestObject, get_nearest_object);
    table.add(Action::GetNearestObjectByTag, get_nearest_object_by_tag);
    table.add(Action::GetNearestObjectToLocation, |ctx: &mut Ctx<'_>, filter: i32, place: Arc<Location>, nth: i32| {
        nearest(ctx, filter, Origin::Point(place.position), nth)
    });
    table.add(Action::PrintObject, |ctx: &mut Ctx<'_>, object: ObjectId| {
        ctx.output.printed.push(format!("{:x}", object.raw()));
    });
    table.add(Action::GetPosition, get_position);
    table.add(Action::GetLocation, get_location);
    table.add(Action::GetFacing, get_facing);
    table.add(Action::GetDistanceBetween, get_distance_between);
    table.add(Action::GetDistanceBetween2D, get_distance_between_2d);
    table.add(Action::GetDistanceToObject, get_distance_to_object);
    table.add(Action::GetDistanceToObject2D, get_distance_to_object_2d);
    // K2 has more variables than K1.
    table.k1(Action::GetLocalBoolean, get_local_boolean::<96>);
    table.k2(Action::GetLocalBoolean, get_local_boolean::<160>);
    table.k1(Action::SetLocalBoolean, set_local_boolean::<96>);
    table.k2(Action::SetLocalBoolean, set_local_boolean::<160>);
    table.k1(Action::GetLocalNumber, get_local_number::<8>);
    table.k2(Action::GetLocalNumber, get_local_number::<32>);
    table.k1(Action::SetLocalNumber, set_local_number::<8>);
    table.k2(Action::SetLocalNumber, set_local_number::<32>);
    table.add(Action::GetPlotFlag, |ctx: &mut Ctx<'_>, target: ObjectId| {
        ctx.world.objects.get(target).is_some_and(|object| object.plot)
    });
    table.add(Action::SetPlotFlag, |ctx: &mut Ctx<'_>, target: ObjectId, plot: bool| {
        if let Some(object) = ctx.world.objects.get_mut(target) {
            object.plot = plot;
        }
    });
    table.add(Action::GetName, get_name);
    table.add(Action::GetStartingLocation, get_starting_location);
    table.add(Action::GetMatchedSubstring, |ctx: &mut Ctx<'_>, index: i32| {
        let object = ctx.world.objects.get(ctx.caller())?;
        object.ears.matched.get(usize::try_from(index).ok()?).cloned()
    });
    table.add(Action::GetMatchedSubstringsCount, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map_or(0, |object| object.ears.matched.len() as i32)
    });
    table.add(Action::PrintVector, |ctx: &mut Ctx<'_>, vector: Vec3, _: bool| {
        ctx.output.printed.push(format!("{} {} {}", vector.x, vector.y, vector.z));
    });
    table.add(Action::WriteTimestampedLogEntry, |ctx: &mut Ctx<'_>, text: Text| {
        ctx.output.printed.push(text.to_string());
    });
    // Scripts ask whether this is the game as it was sold, and leave out what helped its makers (K1 0x00543840).
    table.add(Action::ShipBuild, |_: &mut Ctx<'_>| true);
    table.k2(Action::GetIsXBox, |_: &mut Ctx<'_>| false);
    table.k2(Action::SetForceAlwaysUpdate, |ctx: &mut Ctx<'_>, target: ObjectId, always: bool| {
        if let Some(object) = ctx.world.objects.get_mut(target) {
            object.always_noticed = always;
        }
    });
    table.add(Action::GetCurrentHitPoints, get_current_hit_points);
    table.add(Action::GetMaxHitPoints, get_max_hit_points);
    table.add(Action::GetIsDead, get_is_dead);
    table.add(Action::SetMinOneHP, set_min_one_hp);
    table.add(Action::SetIsDestroyable, set_is_destroyable);
    table.add(Action::SetFacing, set_facing);
    table.add(Action::SetFacingPoint, set_facing_point);
}

/// An object that has a place, which the module and the area don't.
fn placed<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Object> {
    let object = ctx.world.objects.get(id)?;
    (!matches!(object.object_type(), ObjectType::Module | ObjectType::Area)).then_some(object)
}

fn get_is_object_valid(ctx: &mut Ctx<'_>, object: ObjectId) -> bool {
    ctx.world.objects.contains(object)
}

/// The `OBJECT_TYPE_*` bit. The module, the area and an object that is gone have none (K1 0x0053c610).
fn get_object_type(ctx: &mut Ctx<'_>, object: ObjectId) -> i32 {
    ctx.world.objects.get(object).map_or(0, |object| object.object_type().bit())
}

fn get_tag(ctx: &mut Ctx<'_>, object: ObjectId) -> Text {
    ctx.world.objects.get(object).map(|object| object.tag().clone()).unwrap_or_default()
}

/// The number in hexadecimal (K1 0x00540170).
fn object_to_string(_: &mut Ctx<'_>, object: ObjectId) -> Text {
    format!("{:x}", object.raw()).as_str().into()
}

/// In the words for a man. The module and the area have none (K1 0x0053c080).
fn get_name(ctx: &mut Ctx<'_>, target: ObjectId) -> Text {
    placed(ctx, target).map(|object| object.full_name(ctx.content, Gender::Male)).unwrap_or_default()
}

/// Where the module begins, wherever the party has come in (K1 0x0053f800).
fn get_starting_location(ctx: &mut Ctx<'_>) -> Location {
    let start = module::start(ctx.content);
    start.map(|(position, orientation)| Location { position, orientation }).unwrap_or_default()
}

/// K1 0x0053c280. Counts from 0, among all objects of the module.
fn get_object_by_tag(ctx: &mut Ctx<'_>, tag: Text, nth: i32) -> ObjectId {
    let found = usize::try_from(nth).ok().and_then(|nth| ctx.world.objects.by_tag(tag.as_bytes()).get(nth).copied());
    found.unwrap_or_default()
}

fn get_waypoint_by_tag(ctx: &mut Ctx<'_>, tag: Text) -> ObjectId {
    let objects = &ctx.world.objects;
    let is_waypoint = |id: &&ObjectId| objects.get(**id).map(Object::object_type) == Some(ObjectType::Waypoint);
    objects.by_tag(tag.as_bytes()).iter().find(is_waypoint).copied().unwrap_or_default()
}

/// Which area the lists go through (K1 0x0053c390): the one given, or that of the object that runs the script. There is
/// one area, so it is that or none.
fn is_area_known(ctx: &Ctx<'_>, area: ObjectId) -> bool {
    let caller = ctx.world.objects.get(ctx.caller()).map(Object::object_type);
    area == ctx.world.area.object && ctx.world.objects.contains(area)
        || !matches!(caller, None | Some(ObjectType::Module))
}

fn get_first_object_in_area(ctx: &mut Ctx<'_>, area: ObjectId, filter: i32) -> ObjectId {
    ctx.world.area.cursor = 0;
    find_from_cursor(ctx, area, filter)
}

fn get_next_object_in_area(ctx: &mut Ctx<'_>, area: ObjectId, filter: i32) -> ObjectId {
    ctx.world.area.cursor = ctx.world.area.cursor.saturating_add(1);
    find_from_cursor(ctx, area, filter)
}

/// Goes through the area's list from the cursor on. There is one cursor for all scripts, and an object that moves during
/// a loop can be passed over or come twice.
fn find_from_cursor(ctx: &mut Ctx<'_>, area: ObjectId, filter: i32) -> ObjectId {
    if !is_area_known(ctx, area) {
        return ObjectId::INVALID;
    }
    let placed = ctx.world.objects.placed();
    let rest = placed.iter().zip(0..).skip(ctx.world.area.cursor as usize);
    let mut matching = rest
        .filter(|(id, _)| ctx.world.objects.get(**id).is_some_and(|object| object.object_type().bit() & filter != 0));
    let found = matching.next().map(|(id, at)| (*id, at));
    ctx.world.area.cursor = found.map_or(placed.len() as u32, |(_, at)| at);
    found.map_or(ObjectId::INVALID, |(id, _)| id)
}

/// K1 0x0054b550. Counts from 1.
fn get_nearest_object(ctx: &mut Ctx<'_>, filter: i32, target: ObjectId, nth: i32) -> ObjectId {
    nearest(ctx, filter, Origin::Object(target), nth)
}

fn nearest(ctx: &Ctx<'_>, filter: i32, from: Origin, nth: i32) -> ObjectId {
    let matches = |object: &Object| object.object_type().bit() & filter != 0;
    ctx.world.objects.nearest(from, nth, matches).unwrap_or_default()
}

fn get_nearest_object_by_tag(ctx: &mut Ctx<'_>, tag: Text, target: ObjectId, nth: i32) -> ObjectId {
    let matches = |object: &Object| object.tag().as_bytes().eq_ignore_ascii_case(tag.as_bytes());
    ctx.world.objects.nearest(Origin::Object(target), nth, matches).unwrap_or_default()
}

fn get_position(ctx: &mut Ctx<'_>, object: ObjectId) -> Vec3 {
    placed(ctx, object).map(Object::position).unwrap_or(Vec3::ZERO)
}

/// Where it is and which way it looks. The module, the area and an object that is gone are nowhere (K1 0x0053b840).
fn get_location(ctx: &mut Ctx<'_>, object: ObjectId) -> Location {
    let place = placed(ctx, object);
    place.map(|object| Location { position: object.position(), orientation: object.orientation }).unwrap_or_default()
}

/// The direction in degrees from 0 to 360 against the clock from +X, or -1 for no object (K1 0x00537fe0).
fn get_facing(ctx: &mut Ctx<'_>, object: ObjectId) -> f32 {
    let Some(object) = placed(ctx, object) else { return -1.0 };
    let direction = object.orientation.truncate().normalize_or_zero();
    let angle = real::atan2(direction.y.into(), direction.x.into());
    let degrees = (angle * f64::from(57.29578_f32)) as f32;
    if direction.y < 0.0 { degrees + 360.0 } else { degrees }
}

/// In metres, 0 when one of them doesn't exist (K1 0x00537370).
fn get_distance_between(ctx: &mut Ctx<'_>, a: ObjectId, b: ObjectId) -> f32 {
    distance(ctx, a, b).map_or(0.0, |between| between.length())
}

fn get_distance_between_2d(ctx: &mut Ctx<'_>, a: ObjectId, b: ObjectId) -> f32 {
    distance(ctx, a, b).map_or(0.0, |between| between.truncate().length())
}

/// In metres, -1 when it doesn't exist (K1 0x00537820).
fn get_distance_to_object(ctx: &mut Ctx<'_>, object: ObjectId) -> f32 {
    distance(ctx, ctx.caller(), object).map_or(-1.0, |between| between.length())
}

fn get_distance_to_object_2d(ctx: &mut Ctx<'_>, object: ObjectId) -> f32 {
    distance(ctx, ctx.caller(), object).map_or(-1.0, |between| between.truncate().length())
}

fn distance(ctx: &Ctx<'_>, from: ObjectId, to: ObjectId) -> Option<Vec3> {
    Some(placed(ctx, to)?.position() - placed(ctx, from)?.position())
}

fn get_local_boolean<const COUNT: i32>(ctx: &mut Ctx<'_>, object: ObjectId, index: i32) -> i32 {
    let object = ctx.world.objects.get(object).filter(|_| index < COUNT);
    object.map_or(0, |object| object.locals.switch(index))
}

fn set_local_boolean<const COUNT: i32>(ctx: &mut Ctx<'_>, object: ObjectId, index: i32, value: bool) {
    if let Some(object) = ctx.world.objects.get_mut(object).filter(|_| index < COUNT) {
        object.locals.set_switch(index, value);
    }
}

fn get_local_number<const COUNT: i32>(ctx: &mut Ctx<'_>, object: ObjectId, index: i32) -> i32 {
    let object = ctx.world.objects.get(object).filter(|_| index < COUNT);
    object.map_or(0, |object| object.locals.number(index))
}

fn set_local_number<const COUNT: i32>(ctx: &mut Ctx<'_>, object: ObjectId, index: i32, value: i32) {
    if let Some(object) = ctx.world.objects.get_mut(object).filter(|_| index < COUNT) {
        object.locals.set_number(index, value);
    }
}

/// The hit points of anything but the module and the area.
fn get_current_hit_points(ctx: &mut Ctx<'_>, object: ObjectId) -> i32 {
    placed(ctx, object).map_or(0, |object| object.hit_points)
}

fn get_max_hit_points(ctx: &mut Ctx<'_>, object: ObjectId) -> i32 {
    placed(ctx, object).map_or(0, |object| object.max_hit_points)
}

/// An object that doesn't exist counts as dead. A member of the party counts when it is down (K1 0x0053ecb0, 0x004ef890).
fn get_is_dead(ctx: &mut Ctx<'_>, id: ObjectId) -> bool {
    let Some(object) = ctx.world.objects.get(id) else { return true };
    ctx.world.is_dead(id) || ctx.world.party.contains(id) && object.hit_points < 1
}

fn set_min_one_hp(ctx: &mut Ctx<'_>, object: ObjectId, immortal: bool) {
    if let Some(object) = ctx.world.objects.get_mut(object) {
        object.immortal = immortal;
    }
}

/// K1 0x00542dc0. A dead creature whose body may disappear again does so three seconds later.
fn set_is_destroyable(ctx: &mut Ctx<'_>, destroyable: bool, raiseable: bool, selectable: bool) {
    let caller = ctx.caller();
    let Some(object) = ctx.world.objects.get_mut(caller) else { return };
    object.remains = Remains { destroyable, raiseable, selectable, ..object.remains };
    if destroyable && object.creature().is_some() && ctx.world.is_dead(caller) && !ctx.world.party.contains(caller) {
        area::destroy_later(ctx.world, caller, 3000);
    }
}

/// Turns the object that runs the script to an angle in degrees, against the clock from +X (K1 0x00542830).
fn set_facing(ctx: &mut Ctx<'_>, degrees: f32) {
    face(ctx, direction(f64::from(degrees * 0.017_453_292)));
}

fn set_facing_point(ctx: &mut Ctx<'_>, point: Vec3) {
    let from = get_position(ctx, ctx.caller());
    if let Some(direction) = (point - from).try_normalize() {
        face(ctx, direction);
    }
}

fn face(ctx: &mut Ctx<'_>, direction: Vec3) {
    let caller = ctx.caller();
    if let Some(object) = ctx.world.objects.get_mut(caller) {
        object.orientation = direction;
    }
}
