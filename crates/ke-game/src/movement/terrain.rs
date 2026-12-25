//! What a body meets in an area, and where it can stand.

use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;
use ke_rules::Body;

use super::ground::{Ground, Next, Stretch};
use super::shape::Thing;
use super::sweep::{Contact, Sweep};
use crate::combat;
use crate::content::Content;
use crate::object::{Object, ObjectType};
use crate::world::World;

/// An area as somebody meets it who goes through: the ground, and everything that stands on it at the moment.
///
/// An area without walkmeshes, as many tests have it, is an endless plain.
#[derive(Clone, Debug)]
pub(super) struct Terrain<'a> {
    ground: Option<&'a Ground>,
    /// The doors, then the placeables, each in the order in which they were made.
    things: Vec<Standing<'a>>,
    /// Everybody who is on their feet, from west to east.
    creatures: Vec<Neighbour>,
}

/// A door or placeable that is in the way.
#[derive(Clone, Copy, Debug)]
struct Standing<'a> {
    id: ObjectId,
    is_door: bool,
    /// Whether nobody can open it.
    is_fixed: bool,
    thing: Thing<'a>,
}

/// Somebody who stands in the area.
#[derive(Clone, Copy, Debug)]
pub(super) struct Neighbour {
    pub id: ObjectId,
    pub position: Vec3,
    pub body: Body,
}

/// Somebody who looks for a way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Walker {
    pub id: ObjectId,
    pub body: Body,
    /// Whom it walks to. That one doesn't stand in its way.
    pub target: ObjectId,
    /// Whether it doesn't mind the others at all.
    pub is_alone: bool,
}

/// Whether a place has to be in line with another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Line {
    /// The straight way between the two has to be free, except for creatures.
    Free,
    /// It can be anywhere.
    Any,
}

/// What lies on a straight way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// Nothing.
    Clear,
    /// A wall of the area.
    Wall,
    /// A door or placeable.
    Thing(ObjectId),
    /// A creature.
    Creature(ObjectId),
    /// The floor ends, or there is none at the start.
    Gap,
}

/// Whether those are in the way who stand close to the creature that somebody walks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Crowd {
    /// They are.
    Blocks,
    /// They aren't, or nobody would get through to it.
    Yields,
}

/// How far above its feet a creature looks from, whatever its size.
pub(crate) const EYES: Vec3 = Vec3::new(0.0, 0.0, 1.5);

impl Walker {
    /// A creature that stays where it is.
    pub fn of(world: &World, content: &Content, id: ObjectId) -> Option<Self> {
        let creature = world.objects.get(id)?.creature()?;
        let body = content.bodies().body(creature.appearance);
        Some(Self { id, body, target: ObjectId::INVALID, is_alone: creature.movement.is_alone })
    }

    /// A creature on its way to an object, or to a plain place. There is none for a creature that can't move.
    pub fn new(world: &World, content: &Content, id: ObjectId, target: ObjectId) -> Option<Self> {
        let walker = Self::of(world, content, id)?;
        (!combat::is_out(world, id)).then_some(Self { target, ..walker })
    }
}

impl<'a> Terrain<'a> {
    /// The area as it stands now.
    pub fn new(world: &World, content: &'a Content) -> Self {
        let shapes = content.shapes();
        let standing = move |object: &Object| {
            let is_fixed = object.door().is_none_or(|door| door.fixed);
            Some(Standing { id: object.id(), is_door: object.door().is_some(), is_fixed, thing: shapes.thing(object)? })
        };
        let things = [ObjectType::Door, ObjectType::Placeable].into_iter();
        let things = things.flat_map(|kind| world.objects.of_type(kind).filter_map(standing));
        let bodies = content.bodies();
        let creatures = world.objects.placed().iter().filter_map(|id| {
            let object = world.objects.get(*id)?;
            let body = bodies.body(object.creature()?.appearance);
            (!combat::is_out(world, *id)).then(|| Neighbour { id: *id, position: object.position(), body })
        });
        Self { ground: content.ground(), things: things.collect(), creatures: creatures.collect() }
    }

    /// Notes that somebody has moved.
    pub fn set_position(&mut self, id: ObjectId, position: Vec3) {
        if let Some(at) = self.creatures.iter().position(|other| other.id == id) {
            let creature = Neighbour { position, ..self.creatures.remove(at) };
            let at = self.creatures.partition_point(|other| other.position.x < position.x);
            self.creatures.insert(at, creature);
        }
    }

    pub fn neighbour(&self, id: ObjectId) -> Option<&Neighbour> {
        self.creatures.iter().find(|other| other.id == id)
    }

    /// The height of the floor, or 0 where there is none (K1 0x004bc380).
    pub fn height(&self, point: Vec2) -> f32 {
        self.ground.and_then(|ground| ground.height(point)).unwrap_or(0.0)
    }

    /// The place on the floor at a point.
    pub fn on_floor(&self, point: Vec2) -> Vec3 {
        point.extend(self.height(point))
    }

    fn stretches(&self, from: Vec2, to: Vec2) -> impl Iterator<Item = Stretch<'a>> {
        let plain = self.ground.is_none().then(|| Stretch::on_a_plain(from, to));
        plain.into_iter().chain(self.ground.into_iter().flat_map(move |ground| ground.stretches(from, to)))
    }

    /// What somebody meets on the straight way between two points, with a body of this radius (K1 0x004bcb70).
    pub fn way(&self, walker: &Walker, from: Vec2, to: Vec2, radius: f32) -> Way {
        let mut has_begun = false;
        for stretch in self.stretches(from, to) {
            has_begun = true;
            let (low, high) = (stretch.low - 0.1, stretch.high + walker.body.height + 0.1);
            let start = stretch.from.truncate();
            if Sweep::new(start, stretch.to, radius, low, high).is_some_and(|sweep| sweep.is_stopped(stretch.walls)) {
                return Way::Wall;
            }
            // Doors and things on other floors count, too.
            if let Some(id) = self.thing_on(start, stretch.to, radius, low - 1000.0, high + 1000.0) {
                return Way::Thing(id);
            }
            if !walker.is_alone
                && let Some(other) = self.creature_on(walker, stretch.from, stretch.to, Crowd::Yields)
            {
                return Way::Creature(other.id);
            }
            match stretch.next {
                Next::Arrived => return Way::Clear,
                Next::Nothing => return Way::Gap,
                Next::Room(_) => {}
            }
        }
        // Rooms that don't fit together: the next one has no floor where the last one ends.
        if has_begun { Way::Wall } else { Way::Gap }
    }

    /// Like [`Self::way`] with the whole body, when some creatures make room.
    ///
    /// The original takes the way for free as soon as it meets one of those, whatever comes behind (K1 0x00635af0,
    /// 0x00636a30). Then the trail of a leader who has gone through a door leads through the walls beside it, and his
    /// companions get stuck there.
    pub fn way_past(&self, walker: &Walker, from: Vec2, to: Vec2, makes_room: impl Fn(ObjectId) -> bool) -> Way {
        match self.way(walker, from, to, walker.body.radius) {
            Way::Creature(id) if makes_room(id) => {
                self.way(&Walker { is_alone: true, ..*walker }, from, to, walker.body.radius)
            }
            way => way,
        }
    }

    /// Whether somebody can go straight from one point to another.
    pub fn is_clear(&self, walker: &Walker, from: Vec2, to: Vec2) -> bool {
        self.way(walker, from, to, walker.body.radius) == Way::Clear
    }

    /// Like [`Self::way`], with how the first obstacle on the way stops the body. Nothing is known about the end of a floor.
    pub fn way_and_contact(&self, walker: &Walker, from: Vec2, to: Vec2) -> (Way, Option<Contact>) {
        let radius = walker.body.radius;
        let way = self.way(walker, from, to, radius);
        let first = |a: &(f32, Contact), b: &(f32, Contact)| a.0.total_cmp(&b.0);
        let contact = self.stretches(from, to).find_map(|stretch| {
            let (low, high) = (stretch.low - 0.1, stretch.high + walker.body.height + 0.1);
            let start = stretch.from.truncate();
            let contact = match way {
                Way::Wall => Sweep::new(start, stretch.to, radius, low, high)?.contact(stretch.walls),
                Way::Thing(_) => {
                    let things = self.things.iter();
                    let contacts = things.filter_map(|standing| {
                        standing.thing.contact(start, stretch.to, radius, low - 1000.0, high + 1000.0)
                    });
                    contacts.min_by(first)
                }
                Way::Creature(id) => {
                    let other = self.neighbour(id)?;
                    Some((0.0, other.contact(walker, start, stretch.to.truncate())?))
                }
                Way::Clear | Way::Gap => None,
            };
            contact.map(|(_, contact)| contact)
        });
        (way, contact)
    }

    /// The door or placeable that stops a body between two heights. Of several it is the last one (K1 0x00506650).
    pub fn thing_on(&self, from: Vec2, to: Vec3, radius: f32, low: f32, high: f32) -> Option<ObjectId> {
        self.standing_on(from, to, radius, low, high).next().map(|standing| standing.id)
    }

    /// What a walker runs into on a stride, creatures last (K1 0x00512fd0). Nobody is left out, also not the one that it
    /// walks to.
    pub fn obstacle(&self, walker: &Walker, from: Vec3, to: Vec3) -> Option<ObjectId> {
        let (low, high) = (from.z.min(to.z) - 0.1, from.z.max(to.z) + walker.body.height + 0.1);
        let thing = self.thing_on(from.truncate(), to, walker.body.radius, low, high);
        let walker = Walker { target: ObjectId::INVALID, ..*walker };
        thing.or_else(|| self.creature_on(&walker, from, to, Crowd::Blocks).map(|creature| creature.id))
    }

    /// Whether something stands between two points that nobody can open. Of several things the last one decides
    /// (K1 0x004bdb00).
    pub fn is_shut(&self, from: Vec2, to: Vec2, radius: f32) -> bool {
        let mut things = self.standing_on(from, self.on_floor(to), radius, -1000.0, 1000.0);
        things.next().is_some_and(|standing| standing.is_fixed)
    }

    /// Whether no door or placeable stops a body at the height of these two points.
    pub fn is_free_at_eye_height(&self, from: Vec3, to: Vec3, radius: f32) -> bool {
        self.thing_on(from.truncate(), to, radius, from.z - 0.01, from.z + 0.01).is_none()
    }

    /// The things in the way, the last one first.
    fn standing_on(
        &self,
        from: Vec2,
        to: Vec3,
        radius: f32,
        low: f32,
        high: f32,
    ) -> impl Iterator<Item = &Standing<'a>> {
        let end = to.truncate();
        let around = Vec2::splat(radius);
        let (min, max) = ((from.min(end) - around).extend(low), (from.max(end) + around).extend(high));
        let near = self.things.iter().rev().filter(move |standing| standing.thing.is_near(min, max));
        near.filter(move |standing| standing.thing.stops(from, to, radius, low, high))
    }

    /// The first creature, from west to east, that somebody would run into (K1 0x004bc590, 0x004bba40).
    pub fn creature_on(&self, walker: &Walker, from: Vec3, to: Vec3, crowd: Crowd) -> Option<&Neighbour> {
        /// The original looks no farther to each side.
        const REACH: f32 = 6.0;
        let (start, end) = (from.truncate(), to.truncate());
        if start == end {
            return None;
        }
        let target = self.neighbour(walker.target);
        let first = self.creatures.partition_point(|other| other.position.x < start.x.min(end.x) - REACH);
        let near = self.creatures[first..].iter().take_while(|other| other.position.x <= start.x.max(end.x) + REACH);
        let mut others = near.filter(|other| other.id != walker.id && other.id != walker.target);
        others.find(|other| {
            let position = other.position.truncate();
            let space = other.body.space + walker.body.space + 0.01;
            if distance_to_line(position, start, end) >= space {
                return false;
            }
            // The original takes the height of the walker for a distance here, so this only holds on floors near 0.
            let begins_there = position.extend(0.0).distance_squared(from) <= space * space;
            let is_beside_target = target.is_some_and(|target| {
                target.position.truncate().distance(position) < target.body.space + other.body.space
            });
            begins_there || crowd == Crowd::Blocks || !is_beside_target
        })
    }

    /// Whether there is a floor at a point (K1 0x00506400).
    pub fn is_floor(&self, point: Vec2) -> bool {
        self.ground.is_none_or(|ground| ground.height(point).is_some())
    }

    /// Whether somebody can stand at a place (K1 0x004be5e0).
    pub fn can_stand(&self, walker: &Walker, place: Vec3) -> bool {
        let (from, to) = around(place);
        let (low, high) = (place.z - 0.1, place.z + walker.body.height);
        let radius = walker.body.radius;
        let is_free = |stretch: &Stretch<'_>| {
            let sweep = Sweep::new(stretch.from.truncate(), stretch.to, radius, low, high);
            !sweep.is_some_and(|sweep| sweep.is_stopped(stretch.walls))
        };
        // The last stretch ends at the goal, or the floor ends before it.
        let mut stretches = self.stretches(from.truncate(), to.truncate());
        let arrives = loop {
            match stretches.next() {
                Some(stretch) if !is_free(&stretch) => break false,
                Some(Stretch { next: Next::Room(_), .. }) => {}
                Some(stretch) => break stretch.next == Next::Arrived,
                None => break false,
            }
        };
        arrives
            && self.thing_on(from.truncate(), to, radius, low, high).is_none()
            && self.creature_on(walker, from, to, Crowd::Blocks).is_none()
    }

    /// A place near another where somebody can stand: that place itself, or the first good one in squares around it that
    /// grow up to `reach` (K1 0x004be860).
    pub fn safe_place(&self, walker: &Walker, near: Vec3, reach: f32, line: Line) -> Option<Vec3> {
        let middle = near.truncate();
        let place = self.on_floor(middle);
        if self.can_stand(walker, place) {
            return Some(place);
        }
        let Body { radius, height, .. } = walker.body;
        let is_free_of_doors = |from: Vec3, to: Vec3, low: f32| {
            let high = from.z.max(to.z) + height;
            !self.standing_on(from.truncate(), to, radius, low, high).any(|standing| standing.is_door)
        };
        let (from, to) = around(place);
        let in_line = line == Line::Free && self.is_floor(middle) && is_free_of_doors(from, to, place.z);
        let is_in_line = |place: Vec3| !in_line || is_free_of_doors(place, near, place.z.min(near.z) - 0.1);
        // Steps of the original are as small as the body, which is a centimetre for a brith. It would take minutes.
        let step = radius.max(0.1);
        let count = |length: f32| (length / step) as usize;
        let mut ring = 1.0;
        while ring < reach {
            let (west, south) = (middle.x - ring, middle.y - ring);
            let rows = (0..=count(2.0 * ring))
                .flat_map(|column| [south, middle.y + ring].map(|y| Vec2::new(west + column as f32 * step, y)));
            let row = rows.map(|point| self.on_floor(point)).find(|place| {
                let is_in_sight =
                    || matches!(self.way(walker, place.truncate(), middle, radius), Way::Clear | Way::Creature(_));
                self.can_stand(walker, *place) && (!in_line || is_in_sight()) && is_in_line(*place)
            });
            let columns = [west, middle.x + ring]
                .into_iter()
                .flat_map(|x| (1..=count(2.0 * ring - step)).map(move |row| Vec2::new(x, south + row as f32 * step)));
            let found = row.or_else(|| {
                columns.map(|point| self.on_floor(point)).find(|place| {
                    let is_on_floor = || self.way(walker, place.truncate(), middle, radius) != Way::Gap;
                    self.can_stand(walker, *place) && (!in_line || is_on_floor()) && is_in_line(*place)
                })
            });
            if found.is_some() {
                return found;
            }
            ring += step;
        }
        None
    }

    /// Whether one can see from one point to another. Doors and placeables between the heights of the two points hide what is
    /// behind them, except for two of them; walls do so from their front (K1 0x0050c330).
    pub fn sees(&self, from: Vec3, to: Vec3, ignored: [ObjectId; 2]) -> bool {
        self.sees_past(from, to, |id| ignored.contains(&id))
    }

    /// The same, but past all doors and placeables that `is_ignored` names.
    pub fn sees_past(&self, from: Vec3, to: Vec3, is_ignored: impl Fn(ObjectId) -> bool) -> bool {
        let (low, high) = (from.z.min(to.z), from.z.max(to.z));
        let mut things = self.standing_on(from.truncate(), to, 0.001, low, high);
        things.all(|standing| is_ignored(standing.id))
            && self.ground.is_none_or(|ground| ground.view_ends(from, to).is_none())
    }
}

/// The line of three centimetres that stands for a place.
fn around(place: Vec3) -> (Vec3, Vec3) {
    const HALF: Vec3 = Vec3::new(0.01, 0.01, 0.0);
    (place - HALF, place + HALF)
}

/// How far a point is from a line between two others.
fn distance_to_line(point: Vec2, start: Vec2, end: Vec2) -> f32 {
    let way = end - start;
    let share = ((point - start).dot(way) / way.length_squared()).clamp(0.0, 1.0);
    point.distance(start + way * share)
}

impl Neighbour {
    /// How it stops somebody who comes from this point: like a wall across the line between the two (K1 0x004bc0e0).
    fn contact(&self, walker: &Walker, from: Vec2, to: Vec2) -> Option<Contact> {
        let middle = self.position.truncate();
        let space = self.body.space + walker.body.space + 0.01;
        let nearest = super::sweep::circle_crossings(middle, space, from, to)
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .unwrap_or(from);
        let normal = (nearest - middle).try_normalize()?;
        Some(Contact::Wall { place: middle + normal * space, normal })
    }
}

#[cfg(test)]
mod tests {
    use super::super::ground::tests::{SURFACES, room};
    use super::*;

    fn body() -> Body {
        Body { radius: 0.3, space: 0.5, height: 1.8, ..Body::default() }
    }

    fn walker() -> Walker {
        Walker { id: ObjectId::new(1), body: body(), target: ObjectId::INVALID, is_alone: false }
    }

    #[test]
    fn whoever_makes_room_hides_no_wall_of_the_next_room() {
        let ground = Ground::new([room(0.0, 0.0, Some(1)), room(10.0, 1.0, None)], SURFACES);
        let companion = Neighbour { id: ObjectId::new(7), position: Vec3::new(5.0, -1.0, 0.5), body: body() };
        let terrain = Terrain { ground: Some(&ground), things: Vec::new(), creatures: vec![companion] };
        let from = Vec2::new(2.0, -1.5);
        let (free, wall) = (Vec2::new(15.0, -1.0), Vec2::new(19.5, 1.0));
        let blocked = Way::Creature(companion.id);
        assert_eq!([free, wall].map(|to| terrain.way(&walker(), from, to, 0.3)), [blocked; 2]);
        let past = |to, friend| terrain.way_past(&walker(), from, to, |id| id == ObjectId::new(friend));
        assert_eq!([past(free, 7), past(wall, 7), past(free, 8)], [Way::Clear, Way::Wall, blocked]);
    }

    #[test]
    fn a_hole_between_two_rooms_is_like_a_wall() {
        let way = |x: f32| {
            let ground = Ground::new([room(0.0, 0.0, Some(1)), room(x, 1.0, None)], SURFACES);
            let terrain = Terrain { ground: Some(&ground), things: Vec::new(), creatures: Vec::new() };
            terrain.way(&walker(), Vec2::new(2.0, -1.0), Vec2::new(15.0, -1.0), 0.3)
        };
        assert_eq!([way(10.0), way(10.5)], [Way::Clear, Way::Wall]);
    }
}
