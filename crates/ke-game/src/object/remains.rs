//! How objects go: bodies that stay, bodies that fade, and doors that leave an open hole.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_reflect::Reflect;

use super::{Noise, Object, ObjectType};
use crate::area;
use crate::clock::Time;
use crate::content::Content;
use crate::dialogue;
use crate::door::{self, Leaf};
use crate::encounter;
use crate::event::{Event, What};
use crate::item;
use crate::party;
use crate::placeable::Pose;
use crate::script::Ctx;
use crate::trap;

/// What becomes of an object when it dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Remains {
    /// Whether its body disappears.
    pub destroyable: bool,
    /// Whether it can be brought back to life.
    pub raiseable: bool,
    /// Whether the player can point at its body.
    pub selectable: bool,
    /// Whether it lies dead on the ground.
    pub is_lying: bool,
    /// How it disappears when a script takes it away.
    pub fade: Fade,
}

/// How an object disappears from the picture once it is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Fade {
    /// Whether it is gone at once instead of fading away.
    pub is_sudden: bool,
    /// How long it is still to be seen before it begins to fade, in milliseconds.
    pub delay: u32,
}

impl Default for Remains {
    fn default() -> Self {
        Self { destroyable: true, raiseable: true, selectable: true, is_lying: false, fade: Fade::default() }
    }
}

/// What is still to be seen of objects that are gone, those that went first first. Nothing in the game knows of them any
/// more.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Ghosts {
    all: Vec<Ghost>,
}

/// An object that is gone and still in the picture.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Ghost {
    /// What it was.
    object: Object,
    /// How long it is still to be seen.
    stay: Stay,
}

/// How long something is to be seen that is gone.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
enum Stay {
    /// It begins to fade then.
    Until(Time),
    /// It is gone then, without fading.
    Exactly(Time),
    /// A body, until there are too many.
    WhileFew,
    /// The body of a beast that the player searches itself, as there is no bag beside it.
    Always,
}

/// How long an object takes to fade, in milliseconds (K1 0x0063df60, K2 0x007f12d0).
const FADING: u64 = 2000;

/// How many bodies stay. The next one lets the oldest go (K1 0x006056b0, K2 0x007aaec0).
const BODIES: usize = 3;

/// How long the oldest body waits before it begins to fade, in milliseconds.
const LAST_LOOK: u64 = 1000;

impl Ghosts {
    /// Everything that is still to be seen, and how much of it: 1 is all, 0 nothing.
    pub fn visible(&self, now: Time) -> impl Iterator<Item = (&Object, f32)> {
        self.all.iter().map(move |ghost| {
            let faded = match ghost.stay {
                Stay::Until(end) => now.since(end).min(FADING),
                Stay::Exactly(_) | Stay::WhileFew | Stay::Always => 0,
            };
            (&ghost.object, 1.0 - faded as f32 / FADING as f32)
        })
    }

    /// What is still to be seen, to move on.
    pub(crate) fn objects_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.all.iter_mut().map(|ghost| &mut ghost.object)
    }

    /// Whether the body of a creature lies there and stays for now. As long as it does, the bag with what it carried isn't
    /// to be seen.
    pub fn lies(&self, id: ObjectId) -> bool {
        self.all.iter().any(|ghost| ghost.object.id() == id && matches!(ghost.stay, Stay::WhileFew | Stay::Always))
    }

    fn add(&mut self, object: Object, stay: Stay, now: Time) {
        self.all.push(Ghost { object, stay });
        let few = |ghost: &&mut Ghost| ghost.stay == Stay::WhileFew;
        if self.all.iter_mut().filter(few).count() > BODIES
            && let Some(oldest) = self.all.iter_mut().find(few)
        {
            oldest.stay = Stay::Until(now + LAST_LOOK);
        }
    }

    /// Lets something that is gone fade from the picture.
    pub(crate) fn fade(&mut self, object: Object, now: Time) {
        self.add(object, Stay::Until(now), now);
    }

    /// Forgets what has faded away.
    pub(crate) fn settle(&mut self, now: Time) {
        self.all.retain(|ghost| match ghost.stay {
            Stay::Until(end) => now < end + FADING,
            Stay::Exactly(end) => now < end,
            Stay::WhileFew | Stay::Always => true,
        });
    }
}

/// Why an object goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum End {
    /// It is dead or broken.
    Death,
    /// A script takes it away.
    Script,
}

/// Takes an object out of the world for good.
///
/// The player's character, members of the party and creatures, doors and items that a script has made indestructible stay
/// (K1 0x004fece0, 0x0058b850, 0x0055ee10). A door that leads somewhere stays as an open hole.
pub(crate) fn destroy(ctx: &mut Ctx<'_>, id: ObjectId, end: End) {
    let world = &*ctx.world;
    let Some(object) = world.objects.get(id) else { return };
    let kind = object.object_type();
    let stays = match kind {
        ObjectType::Creature => world.party.player == id || world.party.contains(id) || !object.remains.destroyable,
        ObjectType::Door | ObjectType::Item => !object.remains.destroyable,
        _ => false,
    };
    if stays {
        return;
    }
    if object.door().is_some_and(|door| door.passage.is_some()) {
        return door::leave_hole(ctx, id);
    }
    // K1 forgets this, so that an encounter waits for ever for a creature that a script has taken away.
    let is_missed = end == End::Script && ctx.content.game() == Game::K2 && !world.is_dead(id);
    let fade = object.remains.fade;
    let now = world.clock.now();
    let stay = match (kind, end) {
        (ObjectType::Creature, End::Death) => stay_of_body(object, now, ctx.content),
        (ObjectType::Creature | ObjectType::Placeable, _) if !fade.is_sudden => {
            Some(Stay::Until(now + u64::from(fade.delay)))
        }
        // A mine bursts or is folded up.
        (ObjectType::Trigger, _) => trap::part(ctx, id).map(Stay::Exactly),
        _ => None,
    };
    item::let_go(ctx, id, end);
    if is_missed {
        encounter::lose(ctx.world, id);
    }
    area::leave(ctx.world, id);
    ctx.world.turns.remove(id);
    if let (Some(object), Some(stay)) = (ctx.world.objects.remove(id), stay) {
        ctx.world.ghosts.add(object, stay, now);
    }
    dialogue::vanish(ctx, id);
}

/// How long the body of a dead creature stays. Few appearances say after which time it fades (K1 0x004fece0, 0x0064cc90).
fn stay_of_body(object: &Object, now: Time, content: &Content) -> Option<Stay> {
    let row = usize::try_from(object.creature()?.appearance).ok()?;
    let number = |column: &str| content.table("appearance").and_then(|table| table.int(row, table.column(column)));
    if let Some(delay) = number("fadedelayondeath") {
        let stay = Stay::Until(now + u64::try_from(delay).unwrap_or_default());
        return (!object.remains.fade.is_sudden).then_some(stay);
    }
    let bag = number("body_bag").and_then(|bag| usize::try_from(bag).ok());
    let is_searched = content.table("bodybag").and_then(|table| table.int(bag?, table.column("corpse")));
    Some(if is_searched.is_some_and(|flag| flag != 0) { Stay::Always } else { Stay::WhileFew })
}

/// A door falls open or a placeable to pieces, because it has no hit points left. Gives back the door behind this one,
/// which breaks with it (K1 0x004e0ac0).
pub(crate) fn broke(ctx: &mut Ctx<'_>, id: ObjectId) -> Option<ObjectId> {
    let object = ctx.world.objects.get_mut(id)?;
    let place = object.position();
    if let Some(placeable) = object.placeable_mut() {
        placeable.pose = Pose::Destroyed;
        Noise::Destroyed.play(ctx.content, "placeables", placeable.appearance, place, ctx.output);
        return None;
    }
    object.door()?;
    door::swing(ctx, id, Leaf::Destroyed);
    let other = door::linked(ctx, id)?;
    let is_whole = ctx.world.objects.get(other)?.door()?.goal() != Leaf::Destroyed;
    is_whole.then_some(other)
}

/// Lets an object disappear after some seconds (K1 0x0052ff20). It is still to be seen for a while after that, unless the
/// script wants it gone at once.
pub(crate) fn destroy_object(
    ctx: &mut Ctx<'_>,
    id: ObjectId,
    seconds: f32,
    is_sudden: bool,
    fades_after: f32,
    _: Option<i32>,
) {
    let caller = ctx.caller();
    let millis = |seconds: f32| (f64::from(seconds) * 1000.0) as i64 as u32;
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    object.remains.fade = Fade { is_sudden, delay: millis(fades_after) };
    party::release(ctx, id);
    let due = ctx.world.clock.now() + u64::from(millis(seconds));
    ctx.world.events.post(Event { due, caller, target: id, what: What::Vanish });
}
