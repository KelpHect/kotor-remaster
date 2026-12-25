//! What the rest of the program sees of the world after a step: a picture for the renderer and values for the screens.
//!
//! Both are copies, made only when somebody wants them, so a game without a window doesn't pay for them.

use ke_formats::area::Are;
use ke_formats::{ResId, ResRef, ResType, Rgb};
use ke_frame::{AreaSettings, Attachment, Fog, Instance, InterfaceView, MemberView, Place, Snapshot};
use ke_math::Vec3;
use ke_math::real::atan2;

use crate::content::Content;
use crate::object::{Creature, Object};
use crate::output::Output;
use crate::world::World;

/// The picture of the world after the last step.
pub fn snapshot(world: &World, content: &Content) -> Snapshot {
    let placed = world.objects.placed().iter().filter_map(|id| world.objects.get(*id));
    Snapshot {
        step: world.clock.step(),
        area: area(world.area.name, content),
        instances: placed.filter_map(|object| instance(object, content)).collect(),
        ..Snapshot::default()
    }
}

/// The values that the screens show after the last step.
pub fn view(world: &World, output: &Output) -> InterfaceView {
    let members = world.party.members().iter().filter_map(|id| world.objects.get(*id));
    let party = members.map(|member| MemberView {
        object: member.id(),
        hit_points: member.hit_points,
        max_hit_points: member.max_hit_points,
    });
    InterfaceView { party: party.collect(), printed: output.printed.clone() }
}

/// The light and fog of an area. It has two sets of them, and is either by day or by night (K1 0x00508c50).
fn area(name: ResRef, content: &Content) -> AreaSettings {
    let Some(area) = content.get::<Are>(ResId::new(name, ResType::ARE)) else { return AreaSettings::default() };
    let color = |Rgb([red, green, blue]): Rgb| Vec3::new(red.into(), green.into(), blue.into()) / 255.0;
    let sky = if area.light.is_night { area.light.moon } else { area.light.sun };
    let [near, far] = sky.fog_range;
    AreaSettings {
        layout: name,
        ambient: color(area.light.dynamic_ambient),
        sun: color(sky.diffuse),
        fog: sky.fog.then(|| Fog { color: color(sky.fog_color), near, far }),
        surroundings: area.environment_map,
    }
}

/// How an object is drawn. Waypoints, sounds and the like aren't.
fn instance(object: &Object, content: &Content) -> Option<Instance> {
    let (model, attachments) = if let Some(creature) = object.creature() {
        body(creature, content)?
    } else if let Some(door) = object.door() {
        (model(content, "genericdoors", door.appearance, "modelname")?, Vec::new())
    } else {
        (model(content, "placeables", object.placeable()?.appearance, "modelname")?, Vec::new())
    };
    let direction = object.orientation;
    let bearing = atan2(direction.y.into(), direction.x.into()) as f32;
    let place = Place { position: object.position(), bearing };
    Some(Instance { object: object.id(), model, place, visible: true, motion: None, attachments })
}

/// The models of a creature. Appearances of type B have a body for each kind of armour and a separate head; all others are
/// one model (K1 0x00698a40).
fn body(creature: &Creature, content: &Content) -> Option<(ResRef, Vec<Attachment>)> {
    let table = content.table("appearance")?;
    let row = usize::try_from(creature.appearance).ok()?;
    let is_simple = !table.text(row, table.column("modeltype"))?.eq_ignore_ascii_case("b");
    if is_simple {
        return Some((model(content, "appearance", creature.appearance, "race")?, Vec::new()));
    }
    let head = table.int(row, table.column("normalhead")).and_then(|head| model(content, "heads", head, "head"));
    let head = head.map(|model| Attachment { model, node: "headhook".to_owned() });
    Some((model(content, "appearance", creature.appearance, "modela")?, head.into_iter().collect()))
}

/// A cell that names a model.
fn model(content: &Content, table: &str, row: i32, column: &str) -> Option<ResRef> {
    let table = content.table(table)?;
    ResRef::new(table.text(usize::try_from(row).ok()?, table.column(column))?)
}
