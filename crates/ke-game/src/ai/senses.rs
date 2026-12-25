use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_math::real::cos;
use ke_reflect::Reflect;
use ke_rules::{Creature, Hiding, SenseRolls, Watching, muffled_by_wall};

use super::unseen;
use crate::ambience;
use crate::clock::Time;
use crate::combat;
use crate::content::Content;
use crate::effect::{self, Kind};
use crate::event::{Sense, Signal};
use crate::movement;
use crate::object::{Object, by_rules};
use crate::party::stealth;
use crate::random::Random;
use crate::world::World;

/// The creatures that one notices, in the order in which it noticed them.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Senses {
    noticed: Vec<Noticed>,
    /// How far it sees, in metres.
    pub sight: f32,
    /// How far it hears.
    pub hearing: f32,
    /// How wide the part behind its back is where the player is hard to see, in degrees.
    pub blind_spot: f32,
    /// What it has rolled for hiding and for noticing those who hide.
    rolls: SenseRolls,
    /// When it did that.
    rolled: Time,
    /// How long it takes until somebody pays for it that this creature has seen the leader of the party.
    pub(super) alarm: Option<u64>,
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
        /// The quarter behind the back, which counts for everybody in K1 (K1 0x004f1fd0).
        const QUARTER: f32 = 90.0;
        Self { sight, hearing, blind_spot: QUARTER, ..Self::default() }
    }

    /// Throws the first dice for a new creature (K1 0x004f7a10).
    pub(crate) fn roll(&mut self, random: &mut Random) {
        self.rolls = SenseRolls::first(&mut || random.draw() as u16);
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
    let (sight, hearing) = reach(world, content, observer);
    let range = sight.max(hearing);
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

/// How far a creature sees and hears now. In a fight that is the same for all, except for the one whom the player controls
/// (K1 0x004efc70, 0x004efd20).
pub(crate) fn reach(world: &World, content: &Content, observer: &Object) -> (f32, f32) {
    /// The row of `ranges.2da` for a creature in a fight.
    const IN_FIGHT: usize = 18;
    let Some(creature) = observer.creature() else { return (0.0, 0.0) };
    let senses = &creature.routine.senses;
    let table = content.table("ranges").filter(|_| creature.combat.is_alert() && world.party.leader() != observer.id());
    let range = |column: &str| table.and_then(|table| table.float(IN_FIGHT, table.column(column)));
    (range("PrimaryRange").unwrap_or(senses.sight), range("SecondaryRange").unwrap_or(senses.hearing))
}

/// Lets a creature throw its dice again when the last throw is old (K1 0x00502ac0).
fn roll(world: &mut World, id: ObjectId) {
    let (now, is_hiding) = (world.clock.now(), stealth::is_hidden(world, id));
    let random = &mut world.random.senses;
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let senses = &mut creature.routine.senses;
    if now.since(senses.rolled) >= u64::from(SenseRolls::DURATION) {
        senses.rolled = now;
        senses.rolls.renew(is_hiding, &mut || random.draw() as u16);
    }
}

/// Notes how a creature notices another now, and signals what changed (K1 0x00502ac0, K2 0x00576dc0).
///
/// As long as the view is open, somebody who has been noticed stays noticed, however well he hides then, and nobody asks
/// whether he is heard who is seen already. Members of the party always see and hear each other.
fn compare(world: &mut World, content: &Content, id: ObjectId, other: ObjectId) {
    if id == other {
        return;
    }
    roll(world, id);
    let (Some(me), Some(them)) = (world.objects.get(id), world.objects.get(other)) else { return };
    let Some(before) = me.creature().map(|creature| creature.routine.senses.of(other)) else { return };
    let was = before.unwrap_or(Noticed { creature: other, seen: false, heard: false });
    let glance = Glance::new(world, content, me, them);
    let (seen, heard) = if world.party.contains(id) && world.party.contains(other) {
        (true, true)
    } else if glance.is_open() {
        (was.seen || glance.sees(), was.heard || !was.seen && glance.hears())
    } else {
        (false, glance.hears())
    };

    // What is lost comes before what is new. A stranger is heard before it is seen; one that is known already is seen
    // first. Whoever goes out of view and was only seen so far is heard from then on without a signal.
    let is_quiet = was.seen && !seen;
    let sound = (heard && !was.heard && !is_quiet).then_some(Sense::Heard);
    let sight = (seen && !was.seen).then_some(Sense::Seen);
    let new = if before.is_some() { [sight, sound] } else { [sound, sight] };
    let lost = [(was.heard && !heard).then_some(Sense::Inaudible), is_quiet.then_some(Sense::Vanished)];

    let is_leader = world.party.leader() == other || world.party.player == other;
    let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let noticed = &mut creature.routine.senses.noticed;
    let now = Noticed { creature: other, seen, heard };
    match noticed.iter().position(|noticed| noticed.creature == other) {
        Some(at) if !seen && !heard => drop(noticed.remove(at)),
        Some(at) => noticed[at] = now,
        None if seen || heard => noticed.push(now),
        None => {}
    }
    if sight.is_some() && is_leader {
        unseen::see(&mut creature.routine.senses);
    }
    for sense in lost.into_iter().chain(new).flatten() {
        world.events.signal(world.clock.now(), other, id, Signal::Noticed(other, sense));
    }
}

/// A look at somebody else.
struct Glance<'a> {
    world: &'a World,
    content: &'a Content,
    me: &'a Object,
    them: &'a Object,
    sight: f32,
    hearing: f32,
    /// Whether it can't see the other one at all, because it is blind or the other one is invisible.
    is_blind: bool,
}

impl<'a> Glance<'a> {
    /// How high the eyes are above the ground, for creatures of any size.
    const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);

    fn new(world: &'a World, content: &'a Content, me: &'a Object, them: &'a Object) -> Self {
        let (sight, hearing) = reach(world, content, me);
        let is_blind = me.effects.has(Kind::Blindness) || is_invisible(me, them);
        Self { world, content, me, them, sight, hearing, is_blind }
    }

    fn distance_squared(&self) -> f32 {
        self.them.position().distance_squared(self.me.position())
    }

    /// Whether the other one is here.
    fn is_here(&self) -> bool {
        self.world.objects.placed().contains(&self.them.id())
    }

    /// Whether it would see the other one if that one didn't hide. The leader of the party sees through walls.
    fn is_open(&self) -> bool {
        let range = self.sight.max(self.hearing);
        let is_leader = self.world.party.leader() == self.me.id();
        let is_near = is_leader || self.them.always_noticed || self.distance_squared() < range * range;
        !self.is_blind && self.is_here() && is_near && (is_leader || self.is_clear())
    }

    /// Whether no wall, door or placeable is between the two.
    fn is_clear(&self) -> bool {
        let [from, to] = [self.me, self.them].map(|object| object.position() + Self::EYES);
        movement::sees(self.world, self.content, from, to, [self.me.id(), self.them.id()])
    }

    /// Whether it notices the other one with its eyes when the view is open (K1 0x004f1fd0, K2 0x00578850).
    fn sees(&self) -> bool {
        let is_near = self.them.always_noticed || self.distance_squared() <= self.sight * self.sight;
        let finds = || self.finds(|me, watching, them, hiding| me.spots(watching, them, hiding));
        is_near && (self.me.effects.has(Kind::TrueSeeing) || finds())
    }

    /// Whether it hears the other one, also through walls (K1 0x004fb4b0, K2 0x00577fa0).
    fn hears(&self) -> bool {
        // Whom it can't see at all it only hears within reach of its weapon.
        let range = if self.is_blind {
            self.hearing.min(combat::range(self.world, self.content, self.me, self.them))
        } else {
            self.hearing
        };
        let finds = || self.finds(|me, watching, them, hiding| me.hears(watching, them, hiding, self.surroundings()));
        self.is_here() && self.distance_squared() <= range * range && finds()
    }

    /// Whether a creature that may hide doesn't get past one of the tests for that.
    fn finds(&self, test: impl Fn(&Creature<'_>, &Watching, &Creature<'_>, &Hiding) -> bool) -> bool {
        let Self { world, content, me, them, .. } = *self;
        if !stealth::is_hidden(world, them.id()) {
            return true;
        }
        let rolls =
            |object: &Object| object.creature().map(|creature| creature.routine.senses.rolls).unwrap_or_default();
        let is_still = |object: &Object| !object.animation.wanted().is_walk();
        let is_fighting = me.creature().is_some_and(|creature| creature.combat.is_alert());
        let watching = Watching { is_still: is_still(me), is_fighting, rolls: rolls(me) };
        let hiding = Hiding {
            distance: self.distance_squared().sqrt(),
            is_still: is_still(them),
            is_behind: self.is_behind(),
            rolls: rolls(them),
        };
        let find = |me: &Creature<'_>| by_rules(world, content, them.id(), |them| test(me, &watching, them, &hiding));
        by_rules(world, content, me.id(), find).flatten().unwrap_or(true)
    }

    /// Whether the other one is the one whom the player controls, and stands where this one hardly looks.
    fn is_behind(&self) -> bool {
        let leader = self.world.party.leader();
        let spot = self.me.creature().map_or(0.0, |creature| creature.routine.senses.blind_spot);
        let towards = (self.them.position() - self.me.position()).normalize_or_zero();
        let facing = towards.dot(self.me.orientation.normalize_or_zero());
        self.me.id() != leader
            && self.them.id() == leader
            && f64::from(facing) <= -cos(f64::from(spot * 0.5).to_radians())
    }

    /// What the place does to listening: how loud it is, and what is between the two (K1 0x004fb4b0).
    fn surroundings(&self) -> i32 {
        /// What a wall takes inside, where sound finds a way around it.
        const INSIDE: i32 = -2;
        /// The marks of an area that is inside or under the ground.
        const INNER: u32 = 3;
        let area = ambience::header(self.world, self.content);
        let own = area.map_or(0, |area| area.listen_modifier);
        let wall = self.wall();
        if wall == 0.0 && self.is_clear() {
            own
        } else if area.is_some_and(|area| area.flags & INNER != 0) {
            own + INSIDE
        } else {
            own + muffled_by_wall(wall)
        }
    }

    /// How thick the wall between the two is, in metres: from where the view of the one ends to where that of the other
    /// ends. A view that doesn't end does so in the middle of the area for the original, so a wall with one side is thick.
    fn wall(&self) -> f32 {
        let [from, to] = [self.me, self.them].map(|object| object.position() + Self::EYES);
        let end = |from, to| self.content.ground().and_then(|ground| ground.view_ends(from, to)).unwrap_or_default();
        end(from, to).distance(end(to, from))
    }
}

/// Whether an effect makes somebody invisible to a creature (K1 0x00501950).
fn is_invisible(me: &Object, them: &Object) -> bool {
    /// The kind of invisibility that darkness gives.
    const DARKNESS: i32 = 2;
    let sees_through =
        |kind| me.effects.has(Kind::TrueSeeing) || kind != DARKNESS && me.effects.has(Kind::SeeInvisible);
    them.effects.of(Kind::Invisibility).any(|effect| !sees_through(effect::int(effect, 0)))
}
