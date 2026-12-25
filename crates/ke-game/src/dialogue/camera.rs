//! What the picture of a conversation shows: the face of whoever speaks, both over a shoulder or from the side, what a camera
//! of the area sees, or the flight of a camera that a clip moves.
//!
//! The people move, so their picture is worked out anew in every step (K1 0x006bcf50). It is the business of the game,
//! because the next line can wait for a flight, and because everybody then sees the same.

use std::collections::BTreeMap;

use ke_formats::area::Git;
use ke_formats::dlg::{Dlg, DlgCamera};
use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::{Camera, ObjectId};
use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use super::line::Walk;
use super::stage::SPEAKS;
use crate::animation::Animation;
use crate::appearance::{body_model, door_model, placeable_model};
use crate::clock::Clock;
use crate::content::Content;
use crate::frame;
use crate::movement;
use crate::object::Object;
use crate::world::World;

/// The camera of a conversation.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueCamera")]
pub(super) struct Framing {
    /// Nothing before the first line that has a picture. Until then the player's own camera goes on.
    shot: Option<Shot>,
    /// Which way of framing comes next when a line doesn't say it.
    walk: Walk,
    /// What the lines got that didn't say it: entries and replies by their places in the file.
    chosen: [BTreeMap<u32, u8>; 2],
    /// Whether an entry was shown yet, and whether replies were.
    has_shown: [bool; 2],
    /// On which side of two people the camera stands, for four pairs.
    sides: Vec<Sides>,
    /// How much further away the camera stays when the speaker makes a large gesture.
    range: f32,
    /// The vertical opening angle in degrees. A flight that names none keeps the last one.
    field_of_view: f32,
}

/// What the picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueShot")]
enum Shot {
    /// What the camera of the area with this number sees.
    Place(i32),
    Pair(Pair),
    Flight(Flight),
}

/// Two people who talk.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "DialoguePair")]
struct Pair {
    view: View,
    speaker: ObjectId,
    listener: ObjectId,
    /// How much higher the camera stands, and how much higher it looks.
    offsets: [f32; 2],
    range: f32,
    /// Something is in the way, so the camera comes close.
    is_blocked: bool,
    /// The older way that few conversations ask for: `OldHitCheck`.
    is_old: bool,
}

/// A camera that a clip of a model moves.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueFlight")]
struct Flight {
    model: ResRef,
    clip: ResRef,
    /// The step in which it started.
    since: u64,
    is_endless: bool,
}

/// How two people are shown, by the number that files have for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "DialogueView")]
enum View {
    /// The face of the one who speaks.
    Face,
    /// The one who speaks over the shoulder of the other.
    Shoulder,
    /// Both from the side.
    Both,
}

/// The side of the line between two people on which the camera stands, seen by the one who listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "DialogueSide")]
enum Side {
    Left,
    Right,
}

impl Side {
    fn other(self) -> Self {
        if self == Self::Left { Self::Right } else { Self::Left }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueSides")]
struct Sides {
    speaker: ObjectId,
    listener: ObjectId,
    side: Side,
}

/// What a line without a camera of its own gets (K1 0x005a0f84).
const VIEWS: [u8; Walk::PLACES] = [1, 3, 1, 3, 2, 2, 1, 3, 1, 2, 1, 2, 1, 3, 2, 3, 1, 1, 1];

/// The first line and the first replies get this.
const FIRST_VIEW: u8 = 2;

impl Framing {
    pub fn new(game: Game, file: ResRef) -> Self {
        Self {
            shot: None,
            walk: Walk::new(game, file),
            chosen: Default::default(),
            has_shown: [false; 2],
            sides: Vec::new(),
            range: 0.0,
            field_of_view: 55.0,
        }
    }

    /// The number of the view for an entry. Every entry goes one place further, also one that says what it wants
    /// (K1 0x005a194b).
    pub fn view_of_entry(&mut self, number: u32, own: u32) -> u32 {
        let next = self.next_view(0);
        self.keep(0, number, own, next)
    }

    /// The numbers of the views for a list of replies, which goes one place further together (K1 0x005a1ecc).
    pub fn view_of_replies(&mut self, replies: impl IntoIterator<Item = (u32, u32)>) -> Vec<u32> {
        let next = self.next_view(1);
        replies.into_iter().map(|(number, own)| self.keep(1, number, own, next)).collect()
    }

    fn next_view(&mut self, kind: usize) -> u8 {
        let next = VIEWS[self.walk.next()];
        if std::mem::replace(&mut self.has_shown[kind], true) { next } else { FIRST_VIEW }
    }

    /// A line keeps what it got once.
    fn keep(&mut self, kind: usize, number: u32, own: u32, next: u8) -> u32 {
        if own != 0 { own } else { u32::from(*self.chosen[kind].entry(number).or_insert(next)) }
    }

    /// Whether the camera still flies (K1 0x006412b0).
    pub fn is_flying(&self, content: &Content, step: u64) -> bool {
        let Some(Shot::Flight(flight)) = &self.shot else { return false };
        let length = content.camera_model(flight.model).and_then(|model| model.find_animation(flight.clip.as_str()));
        flight.is_endless || length.is_some_and(|clip| flight.time(step) < clip.length)
    }
}

impl Flight {
    fn time(&self, step: u64) -> f32 {
        (step - self.since) as f32 / Clock::STEPS_PER_SECOND as f32
    }
}

fn framing(world: &mut World) -> Option<&mut Framing> {
    world.dialogue.talk.as_mut().map(|talk| &mut talk.framing)
}

/// The clip of the camera model that a line names (K1 0x006288f0).
fn clip(number: u16) -> Option<ResRef> {
    let (place, ending) = Animation(number).of_cutscene()?;
    // Both games have the same slip in their list.
    let place = if place == 29 { 39 } else { place };
    ResRef::new(&format!("cut{place:03}{ending}"))
}

/// Lets a camera fly, when a line wants that and the conversation has a model for it (K1 0x0062bf70).
pub(super) fn fly(world: &mut World, content: &Content, file: &Dlg, line: &DlgCamera) -> bool {
    let since = world.clock.step();
    let flies = !file.camera_model.is_empty() && (1000..=1727).contains(&line.animation);
    let Some(framing) = framing(world).filter(|_| flies) else { return false };
    let model = content.camera_model(file.camera_model);
    let clip = clip(line.animation).filter(|clip| model.is_some_and(|it| it.find_animation(clip.as_str()).is_some()));
    if let Some(clip) = clip {
        // The numbers from 1400 on go round without end (K1 0x0062ab70).
        let is_endless = line.animation >= 1400;
        framing.shot = Some(Shot::Flight(Flight { model: file.camera_model, clip, since, is_endless }));
    }
    // A new camera is made for the next picture of people, and it knows nothing of the last ones.
    framing.sides.clear();
    if line.field_of_view > 0.0 {
        framing.field_of_view = line.field_of_view;
    }
    true
}

/// Shows what a camera of the area sees. One that isn't there looks down from the origin (K1 0x006306e0).
pub(super) fn show_place(world: &mut World, content: &Content, number: i32) {
    let field_of_view = place(world, content, number).map_or(55.0, |camera| camera.field_of_view);
    if let Some(framing) = framing(world) {
        (framing.shot, framing.field_of_view) = (Some(Shot::Place(number)), field_of_view);
    }
}

/// A script chooses a camera of the area: `SetDialogPlaceableCamera`. A number that no camera has changes nothing
/// (K1 0x0062e900).
pub(super) fn switch(world: &mut World, content: &Content, number: i32) {
    if place(world, content, number).is_some() {
        show_place(world, content, number);
    }
}

/// Shows the one who speaks and the one who listens (K1 0x006306e0, 0x006bd260).
pub(super) fn show_people(world: &mut World, content: &Content, file: &Dlg, view: u32, line: &DlgCamera) {
    let view = match view {
        1 => View::Face,
        2 => View::Shoulder,
        3 => View::Both,
        _ => return,
    };
    let Some(talk) = &world.dialogue.talk else { return };
    let (speaker, listener) = (talk.stage.speaker, talk.stage.listener);
    let gesture = talk.stage.part_of(speaker).unwrap_or(SPEAKS[0]);
    let range = range(world, content, speaker, gesture, view);
    let is_shown = |id| world.objects.contains(id);
    if !is_shown(speaker) || !is_shown(listener) {
        return;
    }
    let Some(framing) = framing(world) else { return };
    framing.range = range;
    // Two pictures from the side in a row are one, also when they are about others.
    if view == View::Both && matches!(framing.shot, Some(Shot::Pair(Pair { view: View::Both, .. }))) {
        return;
    }
    let pair = Pair {
        view,
        speaker,
        listener,
        offsets: [line.height_offset, line.target_offset],
        range,
        is_blocked: false,
        is_old: file.old_hit_check,
    };
    framing.field_of_view = 55.0;
    let side = side(world, content, &pair);
    let is_blocked = Sight::of(world, content, &pair).is_some_and(|sight| sight.is_blocked(&pair, view, side));
    if let Some(framing) = self::framing(world) {
        framing.shot = Some(Shot::Pair(Pair { is_blocked, ..pair }));
    }
}

/// How much further away the camera stays from a face when its owner makes this gesture. When one large gesture follows
/// another, it stays where it was (K1 0x006306e0).
fn range(world: &World, content: &Content, speaker: ObjectId, gesture: Animation, view: View) -> f32 {
    /// The appearance of somebody in K2 for whom the camera steps back a little (K2 0x007c41f0).
    const LARGE_HEAD: i32 = 565;
    if view != View::Face {
        return 0.0;
    }
    let last = world.dialogue.talk.as_ref().map_or(0.0, |talk| talk.framing.range).max(0.0);
    let own = if content.animations().is_in_conversation(gesture) {
        let range = content
            .table("dialoganimations")
            .and_then(|table| table.float(usize::from(gesture.0.checked_sub(10_000)?), table.column("cu_pb_range")));
        let appearance = world.objects.get(speaker).and_then(Object::creature).map(|creature| creature.appearance);
        let more = if content.game() == Game::K2 && appearance == Some(LARGE_HEAD) { 0.25 } else { 0.0 };
        range.unwrap_or(0.0) + more
    } else {
        last
    };
    if own.abs() >= 0.001 && last > 0.0 { last } else { own }
}

/// On which side of two people the camera stands. It is the same whoever speaks, until four other pairs were shown
/// (K1 0x006bcec0).
fn side(world: &mut World, content: &Content, pair: &Pair) -> Side {
    let known = framing(world).and_then(|framing| framing.side_of(pair.speaker, pair.listener));
    if let Some((side, is_turned)) = known {
        return if is_turned && !pair.is_old { side.other() } else { side };
    }
    let side = Sight::of(world, content, pair).map_or(Side::Right, |sight| sight.free_side(pair));
    if let Some(framing) = framing(world) {
        let sides = Sides { speaker: pair.speaker, listener: pair.listener, side };
        match framing.sides.len() {
            4 => framing.sides[0] = sides,
            _ => framing.sides.push(sides),
        }
    }
    side
}

impl Framing {
    /// The side that was found for a pair, and whether the one who spoke then listens now (K1 0x006bb610).
    fn side_of(&self, speaker: ObjectId, listener: ObjectId) -> Option<(Side, bool)> {
        self.sides.iter().find_map(|known| {
            let pair = (known.speaker, known.listener);
            let is_turned = pair == (listener, speaker);
            (pair == (speaker, listener) || is_turned).then_some((known.side, is_turned && speaker != listener))
        })
    }
}

/// Somebody whom a camera shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Person {
    /// Where the object stands.
    foot: Vec3,
    /// How high its head is.
    height: f32,
    /// What the camera looks at: the node `camerahook` of its model, or a place above its foot.
    head: Vec3,
}

impl Person {
    fn of(world: &World, content: &Content, id: ObjectId) -> Option<Self> {
        let object = world.objects.get(id)?;
        let place = frame::place(object);
        let hook = model(object, content).and_then(|model| content.camera_hook(model));
        // Only creatures say how tall they are (K1 0x006974d0, 0x00616fe0).
        let height = match object.creature() {
            Some(_) => hook.map_or(0.5, |hook| hook.z),
            None => 1.5,
        };
        let head = hook.map_or(Vec3::Z * (0.1 + height), |hook| place.turn * hook);
        Some(Self { foot: place.position, height, head: place.position + head })
    }
}

fn model(object: &Object, content: &Content) -> Option<ResRef> {
    let creature = object.creature().map(|creature| body_model(creature, content));
    let door = || object.door().map(|door| door_model(door, content));
    creature.or_else(door).or_else(|| object.placeable().map(|placeable| placeable_model(placeable, content)))?
}

/// Two people, and what can be in the way of a camera that shows them.
struct Sight<'a> {
    world: &'a World,
    content: &'a Content,
    speaker: Person,
    listener: Person,
}

impl<'a> Sight<'a> {
    fn of(world: &'a World, content: &'a Content, pair: &Pair) -> Option<Self> {
        let speaker = Person::of(world, content, pair.speaker)?;
        Some(Self { world, content, speaker, listener: Person::of(world, content, pair.listener)? })
    }

    /// How many of the lines from the people to the camera are interrupted. From the side it is also the one from between
    /// them (K1 0x006bd260).
    fn hidden(&self, pair: &Pair, view: View, side: Side, [speaker, listener]: [Person; 2]) -> usize {
        let eye = pair.place(view, side, &speaker, &listener).0;
        let from = if pair.is_old { [speaker.foot, listener.foot] } else { [speaker.head, listener.head] };
        let hides = |from: Vec3| !movement::sees(self.world, self.content, from, eye, [pair.speaker, pair.listener]);
        if view != View::Both {
            return usize::from(hides(from[0]));
        }
        // The original means the middle of both heads, but adds the height of the one who speaks twice.
        let middle = (speaker.foot + listener.foot) * 0.5;
        let height = 0.1 + (speaker.height - listener.height) * 0.5 + speaker.height;
        let both = if pair.is_old { 0 } else { from.into_iter().filter(|from| hides(*from)).count() };
        both + usize::from(hides(middle + Vec3::Z * height))
    }

    fn is_blocked(&self, pair: &Pair, view: View, side: Side) -> bool {
        self.hidden(pair, view, side, [self.speaker, self.listener]) > 0
    }

    /// The side from which fewer things hide the two, whichever of them speaks (K1 0x006bc600).
    fn free_side(&self, pair: &Pair) -> Side {
        let [there, back] = [[self.speaker, self.listener], [self.listener, self.speaker]];
        let hidden = |side: Side| {
            self.hidden(pair, View::Both, side, there)
                + self.hidden(pair, View::Shoulder, side, there)
                + self.hidden(pair, View::Shoulder, side.other(), back)
        };
        if hidden(Side::Right) <= hidden(Side::Left) { Side::Right } else { Side::Left }
    }
}

impl Pair {
    /// Where the camera stands, and at which point it looks (K1 0x006bb7b0).
    fn place(&self, view: View, side: Side, speaker: &Person, listener: &Person) -> (Vec3, Vec3) {
        let [height, lift] = self.offsets;
        let up = |height: f32| Vec3::Z * height;
        // The older way starts from the feet and adds the heights later.
        let (speaker, listener, tall) = if self.is_old {
            let of_listener = if view == View::Face { speaker.height } else { listener.height };
            (speaker.foot, listener.foot, [speaker.height, of_listener])
        } else {
            (speaker.head, listener.head, [0.0; 2])
        };
        let is_alone = speaker == listener;
        let listener = if is_alone { speaker + Vec3::new(1.5, 1.5, 0.1) } else { listener };
        let degrees: f32 = if view == View::Both { 90.0 } else { 30.0 };
        let turn = Quat::from_rotation_z((if side == Side::Left { degrees } else { -degrees }).to_radians());
        if view == View::Face || !self.is_old && (is_alone || self.is_blocked) {
            let way = speaker + up(tall[0]) - listener - up(tall[1]);
            let way = if self.is_old { way } else { way.truncate().extend(0.0) };
            let range = if self.is_old || is_alone || self.is_blocked { 0.0 } else { self.range };
            let target =
                speaker + up(tall[0]) - way.try_normalize().unwrap_or(Vec3::X) * 0.2 + up(lift - 0.04 - 0.2 * range);
            let back = (turn * way).try_normalize().unwrap_or(Vec3::X) * (0.5 + range);
            return (target - back + up(height + 0.2 * range), target);
        }
        // How far along the line from the listener to the speaker it looks, how far away it stands for every metre between
        // them, and how much lower it takes both and looks and how much higher it stands, for every metre, too.
        let (along, away, lower, below, above) = match view {
            View::Both => (0.5, 1.5, [0.0, 0.0], 0.2, 0.3),
            _ => (0.3, 0.8, [0.1, 0.05], 0.0, 0.0),
        };
        let distance = speaker.distance(listener);
        let listener = listener + up(tall[1] - lower[1] * distance);
        let way = speaker + up(tall[0] - lower[0] * distance) - listener;
        let target = listener + way * along + up(lift - below * distance);
        let back = turn * way;
        let more = if view == View::Shoulder { back.try_normalize().unwrap_or(Vec3::X) * 0.15 } else { Vec3::ZERO };
        (target - back * away - more + up(height + above * distance), target)
    }
}

/// What a camera sees that stands here and looks there, with the sky above.
fn looking(eye: Vec3, target: Vec3, field_of_view: f32) -> Camera {
    let forward = (target - eye).try_normalize().unwrap_or(Vec3::Y);
    let up = forward.cross(Vec3::Z).cross(forward).try_normalize().unwrap_or(Vec3::Y);
    Camera { eye, forward, up, field_of_view, ..Camera::default() }
}

/// What a camera of the area sees (K1 0x0062c030).
fn place(world: &World, content: &Content, number: i32) -> Option<Camera> {
    let area: &Git = content.get(ResId::new(world.area.name, ResType::GIT))?;
    let camera = area.cameras.iter().find(|camera| camera.id == number)?;
    let [w, x, y, z] = camera.orientation;
    let turn = Quat::from_xyzw(x, y, z, w) * Quat::from_rotation_x(camera.pitch.to_radians());
    Some(Camera {
        eye: camera.position + Vec3::Z * camera.height,
        forward: turn * Vec3::NEG_Z,
        up: turn * Vec3::Y,
        field_of_view: camera.field_of_view,
        ..Camera::default()
    })
}

/// What the picture of the conversation shows now. Nothing while the player's own camera goes on.
pub(crate) fn camera(world: &World, content: &Content) -> Option<Camera> {
    let framing = &world.dialogue.talk.as_ref()?.framing;
    let field_of_view = framing.field_of_view;
    match framing.shot? {
        Shot::Place(number) => Some(place(world, content, number).unwrap_or(Camera {
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            ..Camera::default()
        })),
        Shot::Pair(pair) => {
            let speaker = Person::of(world, content, pair.speaker)?;
            let listener = Person::of(world, content, pair.listener)?;
            let (side, is_turned) = framing.side_of(pair.speaker, pair.listener)?;
            let side = if is_turned { side.other() } else { side };
            let (mut eye, target) = pair.place(pair.view, side, &speaker, &listener);
            if pair.is_old && pair.is_blocked {
                // It comes closer until nothing is in the way.
                let wall = content.ground().and_then(|ground| ground.view_ends(target, eye));
                eye = wall.map_or(eye, |wall| wall - (wall - target).try_normalize().unwrap_or(Vec3::X) * 0.1);
            }
            Some(looking(eye, target, field_of_view))
        }
        Shot::Flight(flight) => {
            let model = content.camera_model(flight.model)?;
            let clip = model.find_animation(flight.clip.as_str())?;
            let time = flight.time(world.clock.step());
            let time = if flight.is_endless && clip.length > 0.0 { time % clip.length } else { time };
            let place = model.join(clip).place(model.find_node("camerahook").unwrap_or(0), time);
            Some(Camera {
                eye: place.translation,
                forward: (place.matrix3 * Vec3::NEG_Z).try_normalize().unwrap_or(Vec3::Y),
                up: (place.matrix3 * Vec3::Y).try_normalize().unwrap_or(Vec3::Z),
                field_of_view,
                ..Camera::default()
            })
        }
    }
}
