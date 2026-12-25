use std::collections::{BTreeMap, BTreeSet};

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;

use super::{Object, ObjectType};

/// All objects, and the orders in which scripts find them.
///
/// The lists by tag, by type and by place are kept here and nowhere else. An object can't change its tag, type or
/// position behind their back, because only this type can write those.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Objects {
    all: BTreeMap<ObjectId, Object>,
    /// The number the next object gets.
    next: u32,
    /// Lower-case tags with their objects in the order they were added.
    #[reflect(rebuilt)]
    by_tag: BTreeMap<Vec<u8>, Vec<ObjectId>>,
    #[reflect(rebuilt)]
    by_type: BTreeSet<(ObjectType, ObjectId)>,
    /// The objects that stand in the area, from west to east.
    placed: Vec<ObjectId>,
}

impl Default for Objects {
    fn default() -> Self {
        // Scripts write 0 for the object that runs them, so no object may have that number.
        let next = ObjectId::SELF.raw() + 1;
        Self { all: BTreeMap::new(), next, by_tag: BTreeMap::new(), by_type: BTreeSet::new(), placed: Vec::new() }
    }
}

impl Objects {
    /// Takes in a new object and gives it a number that no object had before.
    pub fn add(&mut self, mut object: Object) -> ObjectId {
        let id = self.reserve(1);
        object.id = id;
        self.list(&object);
        self.all.insert(id, object);
        id
    }

    /// Sets some numbers in a row aside, for things that scripts can name although they aren't here, such as the swoops of a
    /// race. The first of them.
    pub(crate) fn reserve(&mut self, count: u32) -> ObjectId {
        let first = ObjectId::new(self.next);
        self.next += count;
        first
    }

    /// Gives new objects numbers from this one on, unless they are higher already.
    pub(crate) fn keep_free(&mut self, id: ObjectId) {
        self.next = self.next.max(id.raw());
    }

    /// The number that the next object gets.
    pub(crate) fn next_number(&self) -> ObjectId {
        ObjectId::new(self.next)
    }

    /// Takes in an object again that had been taken out. It keeps its number.
    pub(crate) fn put_back(&mut self, object: Object) {
        self.list(&object);
        self.all.insert(object.id, object);
    }

    /// Makes the lists by tag and type again, after the objects were loaded or changed by a tool.
    pub fn rebuild(&mut self) {
        (self.by_tag, self.by_type) = Default::default();
        let all = std::mem::take(&mut self.all);
        for object in all.values() {
            self.list(object);
        }
        self.all = all;
    }

    fn list(&mut self, object: &Object) {
        // The module can't be found by its tag. The original never puts it into the list.
        if object.object_type() != ObjectType::Module {
            self.by_tag.entry(object.tag.as_bytes().to_ascii_lowercase()).or_default().push(object.id);
        }
        self.by_type.insert((object.object_type(), object.id));
    }

    /// Takes an object out for good.
    pub fn remove(&mut self, id: ObjectId) -> Option<Object> {
        self.unplace(id);
        let object = self.all.remove(&id)?;
        self.by_type.remove(&(object.object_type(), id));
        let tag = object.tag.as_bytes().to_ascii_lowercase();
        if let Some(ids) = self.by_tag.get_mut(&tag) {
            ids.retain(|other| *other != id);
            if ids.is_empty() {
                self.by_tag.remove(&tag);
            }
        }
        Some(object)
    }

    /// Takes out all objects for which `keep` doesn't hold.
    pub fn retain(&mut self, keep: impl Fn(&Object) -> bool) {
        let gone: Vec<ObjectId> = self.all.values().filter(|object| !keep(object)).map(Object::id).collect();
        for id in gone {
            self.remove(id);
        }
    }

    /// The object with this number, unless it is gone.
    pub fn get(&self, id: ObjectId) -> Option<&Object> {
        self.all.get(&id)
    }

    /// The object with this number, to change it.
    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut Object> {
        self.all.get_mut(&id)
    }

    /// Whether there is an object with this number.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.all.contains_key(&id)
    }

    /// The objects with this tag, without regard to case, in the order they were added (K1 0x004c5fe0).
    pub fn by_tag(&self, tag: &[u8]) -> &[ObjectId] {
        self.by_tag.get(&tag.to_ascii_lowercase()).map_or(&[], Vec::as_slice)
    }

    /// All objects of a type, oldest first, wherever they are.
    pub fn of_type(&self, kind: ObjectType) -> impl DoubleEndedIterator<Item = &Object> {
        let range = (kind, ObjectId::new(0))..=(kind, ObjectId::new(u32::MAX));
        self.by_type.range(range).filter_map(|(_, id)| self.all.get(id))
    }

    /// The objects that stand in the area, ordered by x. This is the order of `GetFirstObjectInArea`: the original keeps
    /// its list that way for quick searches (K1 0x0050dfd0), so moving an object can change what comes next.
    pub fn placed(&self) -> &[ObjectId] {
        &self.placed
    }

    /// Puts these objects into the area, in the order in which they stood there before.
    pub(crate) fn stand(&mut self, placed: Vec<ObjectId>) {
        self.placed = placed;
    }

    /// Puts an object into the area, at the position it has. Among objects with the same x it comes first.
    pub fn place(&mut self, id: ObjectId) {
        self.unplace(id);
        let Some(x) = self.x(id) else { return };
        let at = self.first_from(x);
        self.placed.insert(at, id);
    }

    /// Takes an object out of the area. It goes on existing.
    pub fn unplace(&mut self, id: ObjectId) {
        self.placed.retain(|other| *other != id);
    }

    /// Moves an object. In the area it passes the neighbours that it now lies beyond (K1 0x00506fe0).
    pub fn set_position(&mut self, id: ObjectId, position: Vec3) {
        let Some(object) = self.all.get_mut(&id) else { return };
        if object.position == position {
            return;
        }
        object.position = position;
        let Some(mut at) = self.placed.iter().position(|other| *other == id) else { return };
        let start = at;
        while self.placed.get(at + 1).is_some_and(|next| self.x(*next) < Some(position.x)) {
            self.placed.swap(at, at + 1);
            at += 1;
        }
        if at != start {
            return;
        }
        while at > 0 && self.x(self.placed[at - 1]) > Some(position.x) {
            self.placed.swap(at, at - 1);
            at -= 1;
        }
    }

    /// The `nth` nearest object in the area that `accept` lets through, counted from 1 (K1 0x0054b550).
    ///
    /// The search goes outwards along x, one to the east, one to the west and so on, and gives up a side once everything
    /// there must be farther away. Two results of the original's way of doing it are visible in the games and kept:
    ///
    /// - From a point, the first object at or east of it is never found, because the search starts beside it.
    /// - The side that is given up first can take one object of the other side with it.
    pub fn nearest(&self, from: Origin, nth: i32, mut accept: impl FnMut(&Object) -> bool) -> Option<ObjectId> {
        let nth = usize::try_from(nth).ok()?.checked_sub(1)?;
        let (position, start) = match from {
            Origin::Object(id) => (self.get(id)?.position, self.placed.iter().position(|other| *other == id)?),
            Origin::Point(point) => (point, Some(self.first_from(point.x)).filter(|start| *start < self.placed.len())?),
        };
        let mut found: Vec<(f32, ObjectId)> = Vec::new();
        let (mut east, mut west) = (true, true);
        let mut offset = 1_isize;
        while east || west {
            let Some(at) = start.checked_add_signed(offset) else {
                (offset, west) = (offset.abs(), false);
                continue;
            };
            let Some(id) = self.placed.get(at) else {
                (offset, east) = (-offset.abs(), false);
                continue;
            };
            let new = !found.iter().any(|(_, other)| other == id);
            if let Some(object) = self.get(*id).filter(|object| new && accept(object)) {
                let along_x = object.position.x - position.x;
                if found.get(nth).is_some_and(|(farthest, _)| *farthest < along_x * along_x) {
                    if offset < 1 {
                        (offset, west) = (offset.abs(), false);
                    } else {
                        (offset, east) = (-offset.abs(), false);
                    }
                }
                let distance = object.position.distance_squared(position);
                let place = found.partition_point(|(other, _)| *other <= distance);
                found.insert(place, (distance, *id));
            }
            let odd = offset % 2 != 0;
            offset = if odd == (offset > 0) && east && west { -offset } else { offset + offset.signum() };
        }
        found.get(nth).map(|(_, id)| *id)
    }

    fn x(&self, id: ObjectId) -> Option<f32> {
        self.get(id).map(|object| object.position.x)
    }

    /// How many objects of the area lie west of `x`.
    fn first_from(&self, x: f32) -> usize {
        self.placed.partition_point(|id| self.x(*id) < Some(x))
    }
}

/// Where a search for the nearest object starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// From an object in the area, which isn't found itself.
    Object(ObjectId),
    /// From a point.
    Point(Vec3),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Kind;

    fn waypoint(tag: &str, x: f32) -> Object {
        Object::new(Kind::Waypoint(Box::default()), tag).at(Vec3::new(x, 0.0, 0.0))
    }

    fn row(xs: &[f32]) -> (Objects, Vec<ObjectId>) {
        let mut objects = Objects::default();
        let ids = xs.iter().map(|x| objects.add(waypoint("wp", *x))).collect::<Vec<_>>();
        ids.iter().for_each(|id| objects.place(*id));
        (objects, ids)
    }

    #[test]
    fn numbers_are_never_used_twice() {
        let mut objects = Objects::default();
        let first = objects.add(waypoint("a", 0.0));
        assert_ne!(first, ObjectId::SELF);
        assert!(objects.remove(first).is_some());
        assert_ne!(objects.add(waypoint("a", 0.0)), first);
        assert!(objects.get(first).is_none() && !objects.contains(first));
    }

    #[test]
    fn tags_are_found_in_the_order_of_creation_without_regard_to_case() {
        let mut objects = Objects::default();
        let ids = ["Trask", "carth", "TRASK"].map(|tag| objects.add(waypoint(tag, 0.0)));
        assert_eq!(objects.by_tag(b"trask"), [ids[0], ids[2]]);
        objects.remove(ids[0]);
        assert_eq!(objects.by_tag(b"tRASK"), [ids[2]]);
        objects.remove(ids[2]);
        assert!(objects.by_tag(b"trask").is_empty() && objects.by_tag(b"nobody").is_empty());
    }

    #[test]
    fn the_area_is_ordered_by_x_and_the_newest_comes_first_among_equals() {
        let (objects, id) = row(&[5.0, 1.0, 9.0, 5.0]);
        assert_eq!(objects.placed(), [id[1], id[3], id[0], id[2]]);
    }

    #[test]
    fn moving_passes_only_neighbours_that_lie_behind() {
        let (mut objects, id) = row(&[1.0, 2.0, 3.0, 4.0]);
        objects.set_position(id[0], Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(objects.placed(), [id[1], id[0], id[2], id[3]], "it stops before an equal one");
        objects.set_position(id[3], Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(objects.placed(), [id[3], id[1], id[0], id[2]]);
        objects.set_position(id[2], Vec3::new(3.0, 5.0, 0.0));
        assert_eq!(objects.placed(), [id[3], id[1], id[0], id[2]], "y doesn't count");
    }

    #[test]
    fn leaving_the_area_keeps_the_object() {
        let (mut objects, id) = row(&[1.0, 2.0]);
        objects.unplace(id[0]);
        objects.set_position(id[0], Vec3::new(9.0, 0.0, 0.0));
        assert_eq!(objects.placed(), [id[1]]);
        assert_eq!(objects.get(id[0]).map(|object| object.position().x), Some(9.0));
    }

    #[test]
    fn the_nearest_are_counted_from_one() {
        let (objects, id) = row(&[0.0, 10.0, 12.0, 13.0, 20.0]);
        let nearest = |nth| objects.nearest(Origin::Object(id[2]), nth, |_| true);
        assert_eq!([1, 2, 3, 4, 5, 0].map(nearest), [Some(id[3]), Some(id[1]), Some(id[4]), Some(id[0]), None, None]);
        let odd = objects.nearest(Origin::Object(id[2]), 1, |object| object.position().x == 20.0);
        assert_eq!(odd, Some(id[4]));
    }

    #[test]
    fn a_far_neighbour_by_x_can_still_be_the_nearest() {
        let mut objects = Objects::default();
        let places = [(0.0, 0.0), (1.0, 50.0), (2.0, 50.0), (30.0, 0.0)];
        let ids = places.map(|(x, y)| objects.add(waypoint("wp", 0.0).at(Vec3::new(x, y, 0.0))));
        ids.iter().for_each(|id| objects.place(*id));
        assert_eq!(objects.nearest(Origin::Object(ids[0]), 1, |_| true), Some(ids[3]));
    }

    /// K1 0x0054b550 starts beside the first object that lies at or east of the point.
    #[test]
    fn from_a_point_the_first_object_to_the_east_is_missed() {
        let (objects, id) = row(&[0.0, 5.0, 9.0]);
        let from = |x| objects.nearest(Origin::Point(Vec3::new(x, 0.0, 0.0)), 1, |_| true);
        assert_eq!(from(4.0), Some(id[0]), "the one at 5 is nearer");
        assert_eq!(from(20.0), None, "nothing lies east of it");
    }

    #[test]
    fn a_type_lists_only_its_own() {
        let mut objects = Objects::default();
        let door = objects.add(Object::new(Kind::Door(Default::default()), "door"));
        objects.add(waypoint("wp", 0.0));
        let doors: Vec<_> = objects.of_type(ObjectType::Door).map(Object::id).collect();
        assert_eq!(doors, [door]);
    }
}
