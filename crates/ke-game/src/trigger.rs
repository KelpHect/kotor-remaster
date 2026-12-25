//! Pieces of ground that notice who comes and goes: triggers, encounters, doors and effects on the ground.

use ke_formats::objects::Utt;
use ke_frame::{ObjectId, WayOutView};
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;
use ke_script::Action;

use crate::area::Area;
use crate::combat;
use crate::content::Content;
use crate::door::Leaf;
use crate::event::Signal;
use crate::module::{self, Passage};
use crate::movement;
use crate::object::{Hook, Object};
use crate::script::{Ctx, Table};
use crate::trap::{self, Trap};
use crate::world::World;

/// What only triggers have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Trigger {
    /// Where it leads, when it is a way out of the area. Such a trigger never runs its script for entering.
    pub passage: Option<Passage>,
    /// The mine that it is.
    pub trap: Option<Box<Trap>>,
}

impl Trigger {
    /// What a template says (K1 0x0058da80).
    pub(crate) fn read(from: &Utt, content: &Content) -> Self {
        const LEADS_AWAY: i32 = 1;
        Self {
            passage: (from.kind == LEADS_AWAY).then(|| Passage::read(&from.link, content)),
            trap: Trap::read(from, content).map(Box::new),
        }
    }
}

/// A piece of ground that notices who is on it. The area keeps those of all its objects in the order in which these came.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Region {
    /// The trigger, encounter, door or effect that it belongs to.
    pub object: ObjectId,
    /// Its corners, one after the other. The height doesn't count.
    pub outline: Vec<Vec3>,
    /// A mine notices everybody who is this near to a point, and its outline only counts for those who run across it.
    pub around: Option<Around>,
    /// Where `GetNextInPersistentObject` goes on in the list of objects.
    pub cursor: u32,
}

/// Everything that is near to a point.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Around {
    /// The point.
    pub center: Vec3,
    /// How near, in metres.
    pub radius: f32,
}

impl Around {
    /// The point of its edge that is nearest to another one (K1 0x0058c8a0).
    pub(crate) fn nearest(self, point: Vec3) -> Vec3 {
        let way = point - self.center;
        // Whoever stands in the middle has nowhere to go.
        if way.length_squared() <= 0.0001 { point } else { self.center + way.normalize_or_zero() * self.radius }
    }
}

impl Region {
    /// The ground inside of these corners.
    pub fn new(object: ObjectId, outline: Vec<Vec3>) -> Self {
        Self { object, outline, around: None, cursor: 0 }
    }

    /// Whether a point is in it (K1 0x0058ce40, 0x00590090, 0x005897d0). Exactly south of a corner it is not, by a slip of the
    /// original.
    pub fn contains(&self, point: Vec3) -> bool {
        if let Some(Around { center, radius }) = self.around {
            return point.distance_squared(center) <= radius * radius;
        }
        // An odd number of sides lies north of a point that is inside.
        let point = point.truncate();
        let north = self.sides().filter(|(from, to)| is_north(*from, *to, point)).count();
        let corners = self.sides().filter(|(_, to)| to.x == point.x);
        let corners = corners.filter(|(from, to)| point.y < to.y || point.y <= from.y).count();
        (north + corners) % 2 == 1
    }

    /// Whether the way from one point to another meets its edge (K1 0x0058cd80).
    pub fn is_crossed(&self, from: Vec3, to: Vec3) -> bool {
        self.meeting(from, to).is_some()
    }

    /// Where a way from one point to another meets its first side that it meets at all. That needn't be the nearest one.
    fn meeting(&self, from: Vec3, to: Vec3) -> Option<Vec2> {
        self.sides().find_map(|(start, end)| meeting(from.truncate(), to.truncate(), start, end))
    }

    /// Its sides, from corner to corner.
    fn sides(&self) -> impl Iterator<Item = (Vec2, Vec2)> {
        let next = self.outline.iter().cycle().skip(1);
        self.outline.iter().zip(next).map(|(from, to)| (from.truncate(), to.truncate()))
    }
}

/// Whether a side lies north of a point. The start of a side counts, its end doesn't.
fn is_north(from: Vec2, to: Vec2, point: Vec2) -> bool {
    fn is_between(from: f32, to: f32, value: f32) -> bool {
        if to <= from { to < value && value <= from } else { from <= value && value < to }
    }
    if from.x == to.x {
        return false;
    }
    let way = to - from;
    let y = from.y - way.y / way.x * (from.x - point.x);
    let is_flat = way.y.abs() <= way.x.abs();
    point.y < y && if is_flat { is_between(from.x, to.x, point.x) } else { is_between(from.y, to.y, y) }
}

/// Where two lines meet, ends included. Lines in the same direction never do (K1 0x0058f840).
fn meeting(from: Vec2, to: Vec2, start: Vec2, end: Vec2) -> Option<Vec2> {
    fn is_between(value: f32, a: f32, b: f32) -> bool {
        a.min(b) <= value && value <= a.max(b)
    }
    let (way, side) = (to - from, end - start);
    if way.dot(side) / way.length() / side.length() == 1.0 {
        return None;
    }
    // The original compares x and y only as far as it needs to, and so do we: rounding decides at the very ends.
    if from.x == to.x {
        let y = side.y / side.x * from.x + (start.y - start.x * (side.y / side.x));
        let meets = is_between(y, start.y, end.y) && is_between(from.x, start.x, end.x) && is_between(y, from.y, to.y);
        return meets.then_some(Vec2::new(from.x, y));
    }
    let slope = way.y / way.x;
    if start.x == end.x {
        let y = slope * start.x + (from.y - from.x * slope);
        let meets = is_between(y, from.y, to.y) && is_between(start.x, from.x, to.x) && is_between(y, start.y, end.y);
        return meets.then_some(Vec2::new(start.x, y));
    }
    let other = side.y / side.x;
    if other == slope {
        return None;
    }
    let height = from.y - slope * from.x;
    let x = (start.y - start.x * other - height) / (slope - other);
    (is_between(x, start.x, end.x) && is_between(x, from.x, to.x)).then(|| Vec2::new(x, slope * x + height))
}

impl Area {
    /// The region of an object.
    pub fn region(&self, object: ObjectId) -> Option<&Region> {
        self.regions.iter().find(|region| region.object == object)
    }

    /// The objects whose regions a point is in, in the order in which they came to the area (K1 0x004bf470).
    fn regions_at(&self, point: Vec3) -> Vec<ObjectId> {
        self.regions.iter().filter(|region| region.contains(point)).map(|region| region.object).collect()
    }
}

/// Moves a creature to the end of a step that it walked, and lets everything hear that notices who comes and goes
/// (K1 0x0051b7b0).
///
/// It also hears of a creature that ran right across it without stopping, but only when the creature came from some other
/// region or goes to one: across a narrow trigger on bare ground one can jump.
pub fn walk(world: &mut World, creature: ObjectId, to: Vec3) {
    let Some((from, before)) = surroundings(world, creature) else { return };
    let now = world.area.regions_at(to);
    if !before.is_empty() || !now.is_empty() {
        let crossed = world.area.regions.iter().filter(|region| region.is_crossed(from, to));
        // Doors only notice who stops in them (K1 0x004bf2c0).
        let is_door = |id: ObjectId| world.objects.get(id).is_some_and(|object| object.door().is_some());
        let crossed: Vec<ObjectId> = crossed.map(|region| region.object).filter(|id| !is_door(*id)).collect();
        tell(world, creature, &before, now, &crossed);
    }
    world.objects.set_position(creature, to);
}

/// Puts a creature somewhere else without a way there, and lets everything hear that notices who comes and goes
/// (K1 0x0051b940).
pub fn jump(world: &mut World, creature: ObjectId, to: Vec3) {
    let Some((_, before)) = surroundings(world, creature) else { return };
    let now = world.area.regions_at(to);
    tell(world, creature, &before, now, &[]);
    world.objects.set_position(creature, to);
}

/// Puts a creature somewhere as if it had always been there, as loading a game does. Nobody hears of it
/// (K1 0x0051b940).
pub fn settle(world: &mut World, creature: ObjectId, to: Vec3) {
    let now = world.area.regions_at(to);
    if let Some(creature) = world.objects.get_mut(creature).and_then(Object::creature_mut) {
        creature.inside = now;
    }
    world.objects.set_position(creature, to);
}

/// Where a creature is and which regions know that it is in them.
fn surroundings(world: &World, creature: ObjectId) -> Option<(Vec3, Vec<ObjectId>)> {
    let object = world.objects.get(creature)?;
    Some((object.position(), object.creature()?.inside.clone()))
}

/// Lets regions hear who left, who came and who ran across, in this order (K1 0x00516020).
fn tell(world: &mut World, creature: ObjectId, before: &[ObjectId], now: Vec<ObjectId>, crossed: &[ObjectId]) {
    let is_leader = world.party.leader() == creature;
    let mut signals = Vec::new();
    let is_door = |id: ObjectId| world.objects.get(id).is_some_and(|object| object.door().is_some());
    for region in before.iter().filter(|region| !now.contains(region)) {
        if !is_door(*region) {
            signals.push((*region, Signal::Exit(creature)));
        }
    }
    for region in now.iter().filter(|region| !before.contains(region)) {
        if !is_door(*region) {
            signals.push((*region, Signal::Enter(creature)));
        } else if is_leader {
            // The leader needn't click a door that leads out of the area: walking into it is enough.
            signals.push((*region, Signal::Click(creature)));
        }
    }
    for region in crossed {
        match (before.contains(region), now.contains(region)) {
            (false, false) => signals.extend([(*region, Signal::Enter(creature)), (*region, Signal::Exit(creature))]),
            (true, true) => signals.extend([(*region, Signal::Exit(creature)), (*region, Signal::Enter(creature))]),
            _ => {}
        }
    }
    let time = world.clock.now();
    for (region, signal) in signals {
        world.events.signal(time, creature, region, signal);
    }
    if let Some(creature) = world.objects.get_mut(creature).and_then(Object::creature_mut) {
        creature.inside = now;
    }
}

/// The way out of the area that the leader looks at, no farther than eight metres away and not behind a wall. When there are
/// several, it is the nearest (K1 0x006920b0, 0x00684660).
///
/// The original looks from the height of the head. For a door it takes the diagonal of the box around the model, and not the
/// ground of the doorway.
pub(crate) fn way_out(world: &World, content: &Content) -> Option<WayOutView> {
    const FAR: f32 = 8.0;
    const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    let leader = world.objects.get(world.party.leader())?;
    let (from, ahead) = (leader.position(), leader.orientation);
    let ways = world.area.regions.iter().filter_map(|region| {
        let object = world.objects.get(region.object)?;
        let passage = object.passage()?;
        if let Some(door) = object.door() {
            let is_open = matches!(door.goal(), Leaf::OpenFromFront | Leaf::OpenFromBehind);
            if !is_open || (object.position() - from).dot(ahead) <= 0.0 {
                return None;
            }
        }
        let place = region.meeting(from, from + ahead * FAR)?.extend(from.z);
        let sees = movement::sees(world, content, from + EYES, place + EYES, [leader.id(), region.object]);
        sees.then(|| (place.distance_squared(from), passage))
    });
    let (_, passage) = ways.min_by(|(first, _), (second, _)| first.total_cmp(second))?;
    Some(WayOutView { name: passage.name.clone(), is_open: module::is_together(world) })
}

/// What a trigger does when it hears of something (K1 0x0058f140).
pub(crate) fn hear(ctx: &mut Ctx<'_>, caller: ObjectId, id: ObjectId, signal: Signal) {
    let Some(object) = ctx.world.objects.get_mut(id) else { return };
    let is_passage = object.trigger().is_some_and(|trigger| trigger.passage.is_some());
    let is_mine = object.trap().is_some();
    let hook = match signal {
        Signal::Enter(creature) => {
            object.last.entering = creature;
            if is_passage {
                return module::cross(ctx, id, creature);
            }
            if is_mine {
                return trap::enter(ctx, id, creature);
            }
            Hook::Enter
        }
        Signal::Exit(creature) => {
            object.last.exiting = creature;
            Hook::Exit
        }
        Signal::Click(creature) => {
            object.last.entering = creature;
            Hook::Click
        }
        Signal::Cross(creature, number) => {
            object.last.entering = creature;
            module::finish_crossing(ctx, id, creature, number);
            return;
        }
        Signal::UserDefined(number) => {
            object.last.user_defined = number;
            // The script runs on whoever sent the event, not on the trigger.
            if let Some(script) = object.hooks.get(Hook::UserDefined) {
                ctx.run(script, caller);
            }
            return;
        }
        Signal::Heartbeat => Hook::Heartbeat,
        Signal::Disarmed => return trap::disarm(ctx, id, caller),
        _ => return,
    };
    ctx.run_hook(id, hook);
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetFirstInPersistentObject, |ctx: &mut Ctx<'_>, id: ObjectId, kind: i32, zone: i32| {
        next_inside(ctx, id, kind, zone, true)
    });
    table.add(Action::GetNextInPersistentObject, |ctx: &mut Ctx<'_>, id: ObjectId, kind: i32, zone: i32| {
        next_inside(ctx, id, kind, zone, false)
    });
}

/// The next living object of a kind on the ground of another one, from west to east. The kind is one bit, or all of them
/// (K1 0x00549360). Nobody is in another zone than the first.
fn next_inside(ctx: &mut Ctx<'_>, id: ObjectId, kind: i32, zone: i32, is_first: bool) -> ObjectId {
    const ANYTHING: i32 = 0x7FFF;
    let world = &*ctx.world;
    let Some(number) = world.area.regions.iter().position(|region| region.object == id).filter(|_| zone == 0) else {
        return ObjectId::INVALID;
    };
    let region = &world.area.regions[number];
    let x = region.outline.iter().map(|corner| corner.x);
    let [west, east] = x.fold([f32::INFINITY, f32::NEG_INFINITY], |[west, east], x| [west.min(x), east.max(x)]);
    let placed = world.objects.placed();
    let start = if is_first {
        placed.partition_point(|id| world.objects.get(*id).is_some_and(|object| object.position().x < west))
    } else {
        region.cursor as usize
    };
    let (mut found, mut cursor) = (ObjectId::INVALID, region.cursor);
    for (place, other) in placed.iter().enumerate().skip(start) {
        let Some(object) = world.objects.get(*other) else { continue };
        if kind != ANYTHING && object.object_type().bit() != kind {
            continue;
        }
        if object.position().x > east {
            cursor = 0;
            break;
        }
        if region.contains(object.position()) && !world.is_dead(*other) && !combat::is_down(world, *other) {
            (found, cursor) = (*other, place as u32 + 1);
            break;
        }
    }
    ctx.world.area.regions[number].cursor = cursor;
    found
}
