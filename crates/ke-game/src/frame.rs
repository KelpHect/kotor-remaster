//! What the rest of the program sees of the world after a step: a picture for the renderer and values for the screens.
//!
//! Both are copies, made only when somebody wants them, so a game without a window doesn't pay for them.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use ke_formats::area::Are;
use ke_formats::gff::Gender;
use ke_formats::{Lyt, ResId, ResRef, ResType, Rgb};
use ke_frame::{
    AreaSettings, Attachment, FigureView, Fog, Instance, InterfaceView, Look, MemberMark, MemberView, MenuView, Motion,
    ObjectId, PersonView, Place, Room, Snapshot, Words,
};
use ke_math::real::atan2;
use ke_math::{Quat, Vec3};

use crate::animation::Play;
use crate::appearance::{self, Guise};
use crate::content::Content;
use crate::item;
use crate::object::{Creature, Object, by_rules};
use crate::output::Output;
use crate::party;
use crate::world::World;
use crate::{combat, effect};

/// The picture of the world after the last step.
pub fn snapshot(world: &World, content: &Content) -> Snapshot {
    let placed = world.objects.placed().iter().filter_map(|id| world.objects.get(*id));
    let ghosts = world.ghosts.visible(world.clock.now());
    let all = placed.map(|object| (object, 1.0)).chain(ghosts);
    let area = area(world.area.name, content);
    let surroundings = Some(area.surroundings).filter(|name| !name.is_empty());
    let instances = all.filter_map(|(object, opacity)| {
        let look = look(object, world, content);
        Some(Instance { opacity, look, ..instance(object, content, surroundings)? })
    });
    Snapshot {
        step: world.clock.step(),
        area,
        rooms: rooms(world, content),
        instances: instances.collect(),
        focus: world.objects.get(world.party.leader()).map_or(world.module.entry, Object::position),
        effects: world.effects.pictures().cloned().collect(),
        room: world.area.scenery.seen_from(),
        ..Snapshot::default()
    }
}

fn rooms(world: &World, content: &Content) -> Vec<Room> {
    let layout = content.get::<Lyt>(ResId::new(world.area.name, ResType::LYT));
    let rooms = layout.map(|layout| layout.rooms.as_slice()).unwrap_or_default();
    let room = |model| Room { model, motions: world.area.scenery.plays(model).map(|play| motion(&play)).collect() };
    rooms.iter().map(|place| room(place.model)).collect()
}

/// The values that the screens show after the last step.
pub fn view(world: &World, content: &Content, output: &Output) -> InterfaceView {
    let members = world.party.members().iter().filter_map(|id| world.objects.get(*id));
    let party = members.map(|object| member(object, world, content));
    InterfaceView {
        pazaak: crate::minigame::pazaak::view(world, content),
        paused: world.clock.is_paused(),
        party: party.collect(),
        summary: world.party.summary.view(),
        conversation: crate::dialogue::view(world, content),
        bark: crate::dialogue::bark_view(world, content),
        printed: output.printed.clone(),
        menu: Arc::new(menu(world, content)),
        visit: item::view::visit(world, content).or_else(|| party::galaxy::view(world)).map(Arc::new),
        ..InterfaceView::default()
    }
}

fn menu(world: &World, content: &Content) -> MenuView {
    let person = |id: &ObjectId| {
        let (right_hand, left_hand) = item::view::hands(world, content, *id).unwrap_or_default();
        PersonView {
            object: *id,
            places: item::view::places(world, content, *id),
            right_hand,
            left_hand,
            ..PersonView::default()
        }
    };
    MenuView {
        people: world.party.members().iter().map(person).collect(),
        credits: world.supplies.purse.credits,
        quests: world.journal.open.view(content),
        ended_quests: world.journal.ended.view(content),
        items: item::view::pack(world, content),
        ..MenuView::default()
    }
}

/// What the portrait of a member of the party shows (K1 0x00687860).
fn member(object: &Object, world: &World, content: &Content) -> MemberView {
    let max_force_points = by_rules(world, content, object.id(), |it| it.max_force_points());
    MemberView {
        object: object.id(),
        name: Words::Own(content.code_page().decode(object.full_name(content, Gender::Male).as_bytes())),
        hit_points: object.all_hit_points(),
        max_hit_points: object.max_hit_points,
        force_points: object.creature().map_or(0, Creature::all_force_points),
        max_force_points: max_force_points.unwrap_or(0),
        is_poisoned: effect::is_poisoned(object),
        mark: mark(object, world, content),
        ..MemberView::default()
    }
}

fn mark(object: &Object, world: &World, content: &Content) -> MemberMark {
    let id = object.id();
    let sheet = object.creature().map(|creature| &creature.sheet);
    if world.is_dead(id) || combat::is_down(world, id) {
        MemberMark::Fallen
    } else if content.rules().zip(sheet).is_some_and(|(rules, sheet)| rules.can_level_up(sheet)) {
        MemberMark::LevelUp
    } else if effect::is_debilitated(world, id) {
        MemberMark::Debilitated
    } else {
        effect::mark(object, content)
    }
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
        sun_ambient: color(sky.ambient),
        fog: sky.fog.then(|| Fog { color: color(sky.fog_color), near, far }),
        surroundings: area.environment_map,
    }
}

/// How an object is drawn. Waypoints, sounds and the like aren't. Creatures and placeables reflect the area around them,
/// unless their looks name something else (K1 0x0063cb70, 0x0064d500).
fn instance(object: &Object, content: &Content, surroundings: Option<ResRef>) -> Option<Instance> {
    let (figure, environment) = if let Some(guise) = Guise::of(object, content) {
        let own = content.looks().creature(guise.appearance).and_then(|look| look.environment);
        (appearance::figure(content, &guise)?, own.or(surroundings))
    } else if let Some(door) = object.door() {
        (FigureView { model: appearance::door_model(door, content)?, ..FigureView::default() }, None)
    } else {
        let model = appearance::placeable_model(object.placeable()?, content)?;
        (FigureView { model, ..FigureView::default() }, surroundings)
    };
    let FigureView { model, texture, mut attachments } = figure;
    attachments.iter_mut().for_each(|head| head.environment = environment);
    let weapons = object.creature().into_iter().flat_map(|creature| creature.manner.hands.weapons(content));
    attachments.extend(weapons.map(|weapon| Attachment {
        model: weapon.model,
        node: weapon.node,
        environment: surroundings.filter(|_| weapon.is_shiny),
        motions: weapon.plays.iter().map(motion).collect(),
        ..Attachment::default()
    }));
    let place = if object.animation.now().is_out_of_place() {
        Place::default()
    } else {
        let facing = object.creature().and_then(|creature| creature.manner.stand.facing());
        Place { position: object.position(), turn: turn(facing.unwrap_or(object.orientation)) }
    };
    Some(Instance {
        object: object.id(),
        model,
        texture,
        place,
        environment,
        motions: object.animation.plays().iter().map(motion).collect(),
        attachments,
        ..Instance::default()
    })
}

/// Whom the head of a creature follows, as long as that one is near enough (K1 0x006146e0).
fn look(object: &Object, world: &World, content: &Content) -> Option<Look> {
    let creature = object.creature()?;
    let (at, reach) = creature.manner.stand.follows()?;
    let [sideways, upwards] = content.looks().creature(creature.appearance)?.arcs?;
    let is_near = world.objects.get(at)?.position().distance(object.position()) <= reach;
    is_near.then_some(Look { at, sideways, upwards })
}

/// The turn of a model that looks this way. Models are made to look along +Y.
fn turn(direction: Vec3) -> Quat {
    Quat::from_rotation_z(atan2(direction.y.into(), direction.x.into()) as f32 - FRAC_PI_2)
}

fn motion(play: &Play) -> Motion {
    let Play { clip, since, from, speed, looping, overlay, blend, weight, fade, cut, length: _ } = *play;
    Motion { clip, since, from, speed, looping, overlay, blend, weight, fade, cut }
}
