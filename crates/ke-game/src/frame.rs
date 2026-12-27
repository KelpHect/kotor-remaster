//! What the rest of the program sees of the world after a step: a picture for the renderer and values for the screens.
//!
//! Both are copies, made only when somebody wants them, so a game without a window doesn't pay for them.

use std::sync::Arc;

use ke_formats::gff::Gender;
use ke_formats::{Game, Lyt, ResId, ResRef, ResType};
use ke_frame::{
    Attachment, FigureView, Follow, Instance, InterfaceView, Look, MemberMark, MemberView, MenuView, Motion, Place,
    PlayerAction, PlayingView, Room, Snapshot, Speech, Words,
};

use crate::ambience;
use crate::animation::{Play, Stand, turn_to_face};
use crate::appearance::{self, Guise};
use crate::content::Content;
use crate::object::{Creature, Object, by_rules};
use crate::output::Output;
use crate::party;
use crate::power;
use crate::target;
use crate::trap;
use crate::world::World;
use crate::{combat, creation, effect, item, map, messages, portrait, trigger};

/// The picture of the world after the last step.
pub fn snapshot(world: &World, content: &Content) -> Snapshot {
    let placed = world.objects.placed().iter().filter_map(|id| world.objects.get(*id)).filter(|object| !object.hidden);
    let ghosts = world.ghosts.visible(world.clock.now());
    let all = placed.map(|object| (object, 1.0)).chain(ghosts);
    let area = ambience::settings(world, content);
    let surroundings = Some(area.surroundings).filter(|name| !name.is_empty());
    let instances = all.filter_map(|(object, opacity)| {
        let (look, speech) = (look(object, world, content), speech(object, world));
        Some(Instance { opacity, look, speech, ..instance(object, world, content, surroundings)? })
    });
    let mut snapshot = Snapshot {
        step: world.clock.step(),
        area,
        rooms: rooms(world, content),
        instances: instances.collect(),
        focus: world.objects.get(world.party.leader()).map_or(world.module.entry, Object::position),
        effects: world.effects.pictures().cloned().collect(),
        flights: world.flights.seen().cloned().collect(),
        follow: follow(world, content),
        room: world.area.scenery.seen_from(),
        camera: crate::dialogue::camera(world, content),
        video: crate::cinema::video(world, content),
        blur: effect::blur(world, content),
        ..Snapshot::default()
    };
    crate::minigame::show(world, content, &mut snapshot);
    snapshot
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
    let (nearby, target) = target::view(world, content);
    let is_k2 = content.game() == Game::K2;
    InterfaceView {
        pazaak: crate::minigame::pazaak::view(world, content),
        minigame: world.minigame.ride.as_ref().and_then(|ride| ride.view(content)),
        paused: world.clock.is_paused(),
        rumble: crate::cinema::rumble(world, content),
        party: party.collect(),
        summary: world.party.summary.view(),
        conversation: crate::dialogue::view(world, content),
        bark: crate::dialogue::bark_view(world, content),
        fade: crate::cinema::fade_view(world),
        movie: crate::cinema::movie_view(world),
        credits: crate::cinema::credits_view(world, content),
        ending: crate::cinema::ending_view(world),
        printed: output.printed.clone(),
        menu: Arc::new(menu(world, content)),
        map: Some(map::view(world, content)),
        visit: item::view::visit(world, content).or_else(|| party::galaxy::view(world)).map(Arc::new),
        playing: PlayingView {
            fight: combat::fight(world, content),
            way_out: trigger::way_out(world, content),
            nearby,
            target,
            actions: [
                power::own(world, content),
                item::view::uses(world, content, item::Use::Medicine),
                item::view::uses(world, content, item::Use::Other),
                item::view::uses(world, content, item::Use::Mine),
                if is_k2 { party::style::offers(world, content) } else { Vec::new() },
                if is_k2 { power::forms(world, content) } else { Vec::new() },
            ],
            switched_on: if is_k2 { switched_on(world) } else { Vec::new() },
            ..party::playing(world, content)
        },
        creation: creation::view(world, content).map(Arc::new),
    }
}

/// What the leader has switched on in K2: its implant, how it fights by itself, and its form (K2 0x0074da40).
fn switched_on(world: &World) -> Vec<PlayerAction> {
    let Some(leader) = world.objects.get(world.party.leader()) else { return Vec::new() };
    let style = leader.creature().map(|creature| PlayerAction::Style(party::style::now(creature)));
    let form = leader.powers.form.map(|form| PlayerAction::Power(form.0));
    [power::implant(world), style, form].into_iter().flatten().collect()
}

fn menu(world: &World, content: &Content) -> MenuView {
    MenuView {
        people: party::people::view(world, content),
        is_home: party::people::is_home(world, content),
        hero: messages::hero(world, content),
        credits: world.supplies.purse.credits,
        has_used_item: item::has_used(world, world.party.leader()),
        quests: world.journal.open.view(content),
        ended_quests: world.journal.ended.view(content),
        items: item::view::pack(world, content),
        talk: world.dialogue.said(content),
        notices: world.messages.view(),
        fights: world.messages.fights(),
        companions: party::choice::companions(world, content),
        choice: party::choice::view(&world.party),
        choice_refusal: party::choice::why_not(world, content.game()),
    }
}

/// What the portrait of a member of the party shows (K1 0x00687860).
fn member(object: &Object, world: &World, content: &Content) -> MemberView {
    let max_force_points = by_rules(world, content, object.id(), |it| it.max_force_points());
    MemberView {
        object: object.id(),
        name: Words::Own(content.code_page().decode(object.full_name(content, Gender::Male).as_bytes())),
        portrait: object.creature().map(|creature| portrait::of(content, creature)).unwrap_or_default(),
        hit_points: object.all_hit_points(),
        max_hit_points: object.max_hit_points,
        force_points: object.creature().map_or(0, Creature::all_force_points),
        max_force_points: max_force_points.unwrap_or(0),
        is_poisoned: effect::is_poisoned(object),
        mark: mark(object, world, content),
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

/// How an object is drawn. Waypoints, sounds and the like aren't. Creatures and placeables reflect the area around them,
/// unless their looks name something else (K1 0x0063cb70, 0x0064d500).
fn instance(object: &Object, world: &World, content: &Content, surroundings: Option<ResRef>) -> Option<Instance> {
    let id = object.id();
    let (figure, environment) = if let Some(mut guise) = Guise::of(object, content) {
        if world.dialogue.hides_headgear(id) {
            guise.mask = None;
        }
        let own = content.looks().creature(guise.appearance).and_then(|look| look.environment);
        (appearance::figure(content, &guise)?, own.or(surroundings))
    } else if let Some(door) = object.door() {
        (FigureView { model: appearance::door_model(door, content)?, ..FigureView::default() }, None)
    } else if let Some(trap) = object.trap() {
        (FigureView { model: trap::model(trap, content)?, ..FigureView::default() }, None)
    } else {
        let model = appearance::placeable_model(object.placeable()?, content)?;
        (FigureView { model, ..FigureView::default() }, surroundings)
    };
    let FigureView { model, texture, mut attachments } = figure;
    attachments.iter_mut().for_each(|head| head.environment = environment);
    let armed = object.creature().filter(|_| !world.dialogue.hides_weapons(id));
    let weapons = armed.into_iter().flat_map(|creature| creature.manner.hands.weapons(content));
    let is_thrown = world.flights.has_weapon_of(id);
    let weapons = weapons.filter(|weapon| !(is_thrown && weapon.node == "rhand"));
    attachments.extend(weapons.map(|weapon| Attachment {
        model: weapon.model,
        node: weapon.node,
        environment: surroundings.filter(|_| weapon.is_shiny),
        motions: weapon.plays.iter().map(motion).collect(),
        ..Attachment::default()
    }));
    let look = object.creature().and_then(|creature| content.looks().creature(creature.appearance));
    Some(Instance {
        object: id,
        model,
        texture,
        place: place(object),
        environment,
        motions: object.animation.plays().iter().map(motion).collect(),
        clips_of: object.animation.stunt(),
        attachments,
        camera_space: look.map_or(0.0, |look| look.camera[0]),
        ..Instance::default()
    })
}

/// What somebody says at the moment.
fn speech(object: &Object, world: &World) -> Option<Speech> {
    let (_, lip, since) = world.dialogue.speech(world.clock.now()).filter(|(speaker, ..)| *speaker == object.id())?;
    Some(Speech { lip, since })
}

/// Whom the free camera follows.
fn follow(world: &World, content: &Content) -> Option<Follow> {
    let leader = world.objects.get(world.party.leader())?;
    let look = content.looks().creature(leader.creature()?.appearance);
    Some(Follow { object: leader.id(), height: look.map_or(0.0, |look| look.camera[1]) })
}

/// Whom the head of a creature follows, as long as that one is near enough (K1 0x006146e0).
fn look(object: &Object, world: &World, content: &Content) -> Option<Look> {
    let creature = object.creature()?;
    let (at, reach) = creature.manner.stand.follows()?;
    let [sideways, upwards] = content.looks().creature(creature.appearance)?.arcs?;
    let is_near = world.objects.get(at)?.position().distance(object.position()) <= reach;
    is_near.then_some(Look { at, sideways, upwards })
}

/// Where the model of an object stands. A clip that moves it through the whole area does so from its origin.
pub(crate) fn place(object: &Object) -> Place {
    if object.animation.now().is_out_of_place() {
        return Place::default();
    }
    let stand = object.creature().map(|creature| &creature.manner.stand);
    let turn = turn_to_face(stand.and_then(Stand::facing).unwrap_or(object.orientation));
    Place { position: object.position(), turn: stand.map_or(turn, |stand| stand.tilt() * turn) }
}

pub(crate) fn motion(play: &Play) -> Motion {
    let Play { clip, since, from, speed, looping, overlay, blend, weight, fade, cut, .. } = *play;
    Motion { clip, since, from, speed, looping, overlay, blend, weight, fade, cut }
}
