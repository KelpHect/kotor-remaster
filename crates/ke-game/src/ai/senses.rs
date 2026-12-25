use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::content::Content;
use crate::event::{Sense, Signal};
use crate::object::Object;
use crate::world::World;

/// The creatures that one notices, in the order in which it noticed them.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Senses {
    noticed: Vec<Noticed>,
    /// How far it sees, in metres.
    pub sight: f32,
    /// How far it hears.
    pub hearing: f32,
}

/// A creature that another notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Noticed {
    /// Which.
    pub creature: ObjectId,
    /// Whether it sees it.
    pub seen: bool,
    /// Whether it hears it.
    pub heard: bool,
}

impl Senses {
    /// The senses of a creature that knows nobody yet.
    pub fn new(sight: f32, hearing: f32) -> Self {
        Self { sight, hearing, noticed: Vec::new() }
    }

    /// Everybody that it notices, in the order in which it did.
    pub(crate) fn noticed(&self) -> &[Noticed] {
        &self.noticed
    }

    /// Lets it know somebody from before.
    pub(crate) fn remember(&mut self, noticed: Noticed) {
        self.noticed.push(noticed);
    }

    /// The senses that a row of `ranges.2da` describes.
    pub(crate) fn in_row(content: &Content, row: usize) -> Option<Self> {
        let ranges = content.table("ranges")?;
        let range = |column: &str| ranges.float(row, ranges.column(column)).unwrap_or_default();
        Some(Self::new(range("PrimaryRange"), range("SecondaryRange")))
    }

    /// Forgets the creatures for which `gone` holds. Nobody hears that they vanished.
    pub(crate) fn forget(&mut self, gone: impl Fn(ObjectId) -> bool) {
        self.noticed.retain(|noticed| !gone(noticed.creature));
    }

    /// How it notices this creature, if it does.
    pub fn of(&self, creature: ObjectId) -> Option<Noticed> {
        self.noticed.iter().find(|noticed| noticed.creature == creature).copied()
    }
}

/// Whom a creature looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// The members of the party.
    Party,
    /// All creatures but those of the party.
    Others,
    /// All creatures.
    Everybody,
}

/// Compares what a creature noticed so far with what it notices now, and lets it hear of every difference
/// (K1 0x0051b050).
pub(super) fn look(world: &mut World, content: &Content, id: ObjectId, whom: Look) {
    let is_player = world.party.player == id;
    // Who isn't in the area yet notices nobody.
    if !is_player && world.is_dead(id) || !world.objects.placed().contains(&id) {
        return;
    }
    let Some(observer) = world.objects.get(id) else { return };
    let Some(senses) = observer.creature().map(|creature| &creature.routine.senses) else { return };
    let range = senses.sight.max(senses.hearing);
    let from = observer.position();
    let in_range = |other: &Object| other.position().distance_squared(from) <= range * range;

    if whom == Look::Party {
        let members = world.party.members().to_vec();
        for member in members {
            let near = world.objects.get(member).is_some_and(|member| in_range(member) || member.always_noticed);
            if near || noticed(world, id, member).is_some() {
                compare(world, content, id, member);
            }
        }
        return;
    }

    // First whom it knows already, the last one first, then who came near, from west to east.
    let looks_for = |world: &World, other: ObjectId| whom == Look::Everybody || !world.party.contains(other);
    let known: Vec<ObjectId> = senses.noticed.iter().rev().map(|noticed| noticed.creature).collect();
    for other in known {
        if !world.objects.contains(other) {
            forget(world, id, other);
        } else if looks_for(world, other) {
            compare(world, content, id, other);
        }
    }
    let near: Vec<ObjectId> = world
        .objects
        .placed()
        .iter()
        .filter_map(|other| world.objects.get(*other))
        .filter(|other| other.creature().is_some() && other.id() != id)
        // From west to east the search goes no farther than the range, also for those (K2 0x005d0f30).
        .filter(|other| in_range(other) || other.always_noticed && (other.position().x - from.x).abs() <= range)
        .map(Object::id)
        .collect();
    for other in near {
        if noticed(world, id, other).is_none() && looks_for(world, other) {
            compare(world, content, id, other);
        }
    }
}

fn noticed(world: &World, observer: ObjectId, other: ObjectId) -> Option<Noticed> {
    world.objects.get(observer)?.creature()?.routine.senses.of(other)
}

fn forget(world: &mut World, observer: ObjectId, other: ObjectId) {
    if let Some(creature) = world.objects.get_mut(observer).and_then(Object::creature_mut) {
        creature.routine.senses.noticed.retain(|noticed| noticed.creature != other);
    }
}

/// Notes how a creature notices another now, and signals what changed (K1 0x00502ac0).
///
/// Members of the party always see and hear each other, and their leader sees through walls. Sound goes through
/// walls for everybody (K1 0x004fb4b0). Nobody hides yet, and closed doors don't block the view yet.
fn compare(world: &mut World, content: &Content, id: ObjectId, other: ObjectId) {
    /// How high the eyes are above the ground, for creatures of any size.
    const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    if id == other {
        return;
    }
    let (Some(observer), Some(target)) = (world.objects.get(id), world.objects.get(other)) else { return };
    let Some(senses) = observer.creature().map(|creature| &creature.routine.senses) else { return };
    let distance = target.position().distance_squared(observer.position());
    let together = world.party.contains(id) && world.party.contains(other);
    let is_clear = || {
        let (from, to) = (observer.position() + EYES, target.position() + EYES);
        world.party.leader() == id || content.ground().is_none_or(|ground| ground.view_ends(from, to).is_none())
    };
    let is_near = distance <= senses.sight * senses.sight || target.always_noticed;
    let is_here = world.objects.placed().contains(&other);
    let seen = is_here && (together || is_near && is_clear());
    let heard = is_here && (together || distance <= senses.hearing * senses.hearing);

    let before = senses.of(other);
    let was = before.unwrap_or(Noticed { creature: other, seen: false, heard: false });
    // What is lost comes before what is new. A stranger is heard before it is seen; one that is known already is seen
    // first.
    let mut changes = Vec::new();
    let mut signal = |changed: bool, sense: Sense| {
        if changed {
            changes.push(sense);
        }
    };
    signal(was.heard && !heard, Sense::Inaudible);
    signal(was.seen && !seen, Sense::Vanished);
    if before.is_some() {
        signal(!was.seen && seen, Sense::Seen);
        signal(!was.heard && heard, Sense::Heard);
    } else {
        signal(heard, Sense::Heard);
        signal(seen, Sense::Seen);
    }

    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let noticed = &mut creature.routine.senses.noticed;
    let now = Noticed { creature: other, seen, heard };
    match noticed.iter().position(|noticed| noticed.creature == other) {
        Some(at) if !seen && !heard => drop(noticed.remove(at)),
        Some(at) => noticed[at] = now,
        None if seen || heard => noticed.push(now),
        None => {}
    }
    for sense in changes {
        world.events.signal(world.clock.now(), other, id, Signal::Noticed(other, sense));
    }
}
