//! Doors: how they stand, how they come to stand differently, and who hears of it.

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Action;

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
    /// How it stands. While it moves, it is still in the way as it was before.
    leaf: Leaf,
    /// How it will stand, and from when on.
    moving: Option<(Leaf, Time)>,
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
    /// Broken. Nothing of it is in the way any more.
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
        Self { leaf, ..Self::default() }
    }

    /// How it stands. This decides who can walk and see through it, and what scripts are told (K1 0x00539e20).
    pub fn leaf(&self) -> Leaf {
        self.leaf
    }

    /// How it stands when it has stopped moving.
    pub fn goal(&self) -> Leaf {
        self.moving.map_or(self.leaf, |(goal, _)| goal)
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

/// Lets a door move until it stands as `leaf` says (K1 0x00589600).
pub(crate) fn swing(ctx: &mut Ctx<'_>, id: ObjectId, leaf: Leaf) {
    let now = ctx.world.clock.now();
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let place = object.position();
    let Some(door) = object.door_mut() else { return };
    if door.goal() == leaf {
        return;
    }
    door.moving = Some((leaf, now + SWING));
    let noise = match leaf {
        Leaf::Closed => Noise::Closed,
        Leaf::OpenFromFront | Leaf::OpenFromBehind => Noise::Opened,
        Leaf::Destroyed => Noise::Destroyed,
    };
    /// How high above the ground a door is heard (K1 0x00684030).
    const HEIGHT: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    noise.play(ctx.content, "genericdoors", door.appearance, place + HEIGHT, ctx.output);
}

/// How long a door moves, in milliseconds.
const SWING: u64 = 1000;

/// Lets the doors arrive that have moved long enough. In the original the picture says so, after everybody has had a turn
/// (K1 0x00683f00).
pub(crate) fn settle(ctx: &mut Ctx<'_>) {
    let now = ctx.world.clock.now();
    let arrived = |object: &Object| object.door().and_then(|door| door.moving).is_some_and(|(_, due)| due <= now);
    let arrived: Vec<ObjectId> =
        ctx.world.objects.of_type(ObjectType::Door).filter(|door| arrived(door)).map(Object::id).collect();
    for id in arrived {
        if let Some(door) = ctx.world.objects.get_mut(id).and_then(Object::door_mut)
            && let Some((leaf, _)) = door.moving.take()
        {
            door.leaf = leaf;
        }
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetIsOpen, get_is_open);
}

/// A destroyed door counts as open, one that still opens as closed (K1 0x00539e20).
fn get_is_open(ctx: &mut Ctx<'_>, target: ObjectId) -> bool {
    let Some(object) = ctx.world.objects.get(target) else { return false };
    object.door().is_some_and(|door| door.leaf() != Leaf::Closed)
        || object.placeable().is_some_and(|placeable| placeable.pose == crate::placeable::Pose::Open)
}
