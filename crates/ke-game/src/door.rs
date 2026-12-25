//! Doors: how they stand, how they come to stand differently, and who hears of it.

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::animation::{self, Animation};
use crate::clock::Time;
use crate::module::Passage;
use crate::object::{Hook, Lock, Noise, Object, ObjectType};
use crate::script::{Ctx, Table};

/// What only doors have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Door {
    /// The row in `genericdoors.2da`.
    pub appearance: i32,
    /// How far its walkmesh is turned, in radians against the clock from the model's own direction.
    pub bearing: f32,
    /// Whether it is only scenery. The original doesn't update such doors.
    pub fixed: bool,
    /// Its lock.
    pub lock: Lock,
    /// Where it leads, when it is a way out of the area.
    pub passage: Option<Passage>,
    /// How it stands in the way.
    leaf: Leaf,
    /// How it will stand, or how it looks when it is broken.
    goal: Leaf,
    /// When it does.
    arrives: Option<Time>,
    /// Whether only an open hole is left of it.
    hole: bool,
}

/// How a door stands. The numbers are those of the files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Leaf {
    /// Shut.
    #[default]
    Closed = 0,
    /// Open, by somebody who stood before it.
    OpenFromFront = 1,
    /// Open, by somebody who stood behind it.
    OpenFromBehind = 2,
    /// Broken.
    Destroyed = 3,
}

impl Leaf {
    pub(crate) fn from_file(number: u8) -> Self {
        match number {
            1 => Self::OpenFromFront,
            2 => Self::OpenFromBehind,
            3 => Self::Destroyed,
            _ => Self::Closed,
        }
    }
}

impl Door {
    /// A door that stands still.
    pub(crate) fn standing(leaf: Leaf) -> Self {
        Self { leaf, goal: leaf, hole: leaf == Leaf::Destroyed, ..Self::default() }
    }

    /// How it stands in the way, which decides who can walk and see through it, and what scripts are told
    /// (K1 0x00539e20). While it moves, that is as it was before. A broken door stays as it was, too, until it
    /// [is a hole](Self::is_hole).
    pub fn leaf(&self) -> Leaf {
        self.leaf
    }

    /// How it looks when it has stopped moving.
    pub fn goal(&self) -> Leaf {
        self.goal
    }

    /// Whether nothing of it is in the way any more, two seconds after it broke. Only a door that leads somewhere stays
    /// like that.
    pub fn is_hole(&self) -> bool {
        self.hole
    }
}

/// Somebody opens a door, whether it is locked or not: it swings away from them, and so does the door it is linked to
/// (K1 0x00589c70). Only the first one hears of it.
pub(crate) fn open(ctx: &mut Ctx<'_>, id: ObjectId, opener: ObjectId) {
    let Some(door) = ctx.world.objects.get(id).filter(|door| door.door().is_some()) else { return };
    let is_before = |opener: &Object| (opener.position() - door.position()).dot(door.orientation) > 0.0;
    let leaf =
        if ctx.world.objects.get(opener).is_some_and(is_before) { Leaf::OpenFromFront } else { Leaf::OpenFromBehind };
    if let Some(door) = ctx.world.objects.get_mut(id) {
        door.last.opened_by = opener;
    }
    swing_both(ctx, id, leaf);
    ctx.run_hook(id, Hook::Open);
}

/// Somebody closes a door, and the one it is linked to.
pub(crate) fn close(ctx: &mut Ctx<'_>, id: ObjectId, closer: ObjectId) {
    let Some(door) = ctx.world.objects.get_mut(id).filter(|door| door.door().is_some()) else { return };
    door.last.closed_by = closer;
    swing_both(ctx, id, Leaf::Closed);
    ctx.run_hook(id, Hook::Close);
}

fn swing_both(ctx: &mut Ctx<'_>, id: ObjectId, leaf: Leaf) {
    swing(ctx, id, leaf);
    if let Some(other) = linked(ctx, id) {
        swing(ctx, other, leaf);
    }
}

/// The door on the other side, when it is in this module, too (K1 0x00589580). The original looks for the first thing with
/// that tag, so another thing of the same tag hides the door.
pub(crate) fn linked(ctx: &Ctx<'_>, id: ObjectId) -> Option<ObjectId> {
    let passage = ctx.world.objects.get(id)?.door()?.passage.as_ref()?;
    let other = *ctx.world.objects.by_tag(passage.target.as_bytes()).first()?;
    ctx.world.objects.get(other).filter(|other| other.object_type() == ObjectType::Door).map(Object::id)
}

/// How high above the ground a door is heard (K1 0x00684030).
pub(crate) const EAR: Vec3 = Vec3::new(0.0, 0.0, 1.5);

/// Lets a door move until it stands as `leaf` says (K1 0x00589600).
pub(crate) fn swing(ctx: &mut Ctx<'_>, id: ObjectId, leaf: Leaf) {
    let now = ctx.world.clock.now();
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(before) = object.door().map(Door::goal).filter(|before| *before != leaf && *before != Leaf::Destroyed)
    else {
        return;
    };
    let clip = match (before, leaf) {
        (Leaf::Closed, Leaf::OpenFromFront) => Some(Animation::DOOR_OPENS),
        (Leaf::Closed, Leaf::OpenFromBehind) => Some(Animation::DOOR_OPENS_OTHER_WAY),
        (Leaf::OpenFromFront, Leaf::Closed) => Some(Animation::DOOR_SHUTS),
        (Leaf::OpenFromBehind, Leaf::Closed) => Some(Animation::DOOR_SHUTS_OTHER_WAY),
        // From one side to the other, or broken: no clip moves it, so it stays in the way as it was.
        _ => None,
    };
    let millis = clip.map(|clip| animation::millis_to(ctx.content, object, clip, "door"));
    let place = object.position();
    let Some(door) = ctx.world.objects.get_mut(id).and_then(Object::door_mut) else { return };
    door.goal = leaf;
    if let Some(millis) = millis {
        // When it is on its way already, it arrives at the end of that, wherever it goes now.
        door.arrives.get_or_insert(now + u64::from(millis));
    }
    let noise = match leaf {
        Leaf::Closed => Noise::Closed,
        Leaf::OpenFromFront | Leaf::OpenFromBehind => Noise::Opened,
        Leaf::Destroyed => Noise::Destroyed,
    };
    noise.play(ctx.content, "genericdoors", door.appearance, place + EAR, ctx.output);
}

/// Leaves nothing of a door but the way through it (K1 0x0058b850).
pub(crate) fn leave_hole(ctx: &mut Ctx<'_>, id: ObjectId) {
    swing(ctx, id, Leaf::Destroyed);
    if let Some(door) = ctx.world.objects.get_mut(id).and_then(Object::door_mut) {
        door.hole = true;
    }
}

/// Lets the doors arrive that have moved long enough. In the original an event in the clip says so, or its end, after
/// everybody has had a turn (K1 0x00683f00).
pub(crate) fn settle(ctx: &mut Ctx<'_>) {
    let now = ctx.world.clock.now();
    let has_arrived = |object: &Object| object.door().and_then(|door| door.arrives).is_some_and(|due| due <= now);
    let doors = ctx.world.objects.of_type(ObjectType::Door);
    let arrived: Vec<ObjectId> = doors.filter(|door| has_arrived(door)).map(Object::id).collect();
    for id in arrived {
        if let Some(door) = ctx.world.objects.get_mut(id).and_then(Object::door_mut) {
            door.arrives = None;
            if door.goal != Leaf::Destroyed {
                door.leaf = door.goal;
            }
        }
    }
}

/// Shuts a door at once, without a sound or a clip, and nobody hears of it (K1 0x00548310, K2 0x0069a520).
fn shut(ctx: &mut Ctx<'_>, id: ObjectId) {
    if let Some(door) = ctx.world.objects.get_mut(id).and_then(Object::door_mut) {
        (door.leaf, door.goal, door.arrives) = (Leaf::Closed, Leaf::Closed, None);
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetIsOpen, get_is_open);
    table.k1(Action::YavinHackCloseDoor, shut);
    table.k2(Action::YavinHackDoorClose, shut);
}

/// A door that still opens counts as closed, and so does one that broke while it was shut (K1 0x00539e20).
fn get_is_open(ctx: &mut Ctx<'_>, target: ObjectId) -> bool {
    let Some(object) = ctx.world.objects.get(target) else { return false };
    object.door().is_some_and(|door| door.leaf() != Leaf::Closed)
        || object.placeable().is_some_and(|placeable| placeable.pose == crate::placeable::Pose::Open)
}
