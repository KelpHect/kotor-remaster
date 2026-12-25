//! What doors and placeables stop: their walkmeshes, and how they stand in the area.

use std::sync::Arc;

use ke_formats::Walkmesh;
use ke_math::{Vec2, Vec3};

use super::faces::{Face, Faces};
use super::sweep::{Contact, Sweep};
use crate::door::Leaf;
use crate::object::{Meshes, Object};

/// The walkmeshes of all doors and placeables that the tables of a game know, by their rows.
#[derive(Clone, Debug, Default)]
pub struct Shapes {
    /// One for each way in which a door can stand but destroyed.
    doors: Vec<[Option<Shape>; 3]>,
    placeables: Vec<Option<Shape>>,
}

/// The walkmesh of a door or placeable, relative to its place and turn. Every face stops a body, whatever its surface.
#[derive(Clone, Debug)]
struct Shape {
    faces: Faces,
}

/// How something stands in the area: its place, and which way its own X axis points, with the length 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stand {
    position: Vec3,
    axis: Vec2,
}

/// A door or placeable that stands in the way of a body.
#[derive(Clone, Copy, Debug)]
pub(super) struct Thing<'a> {
    stand: Stand,
    /// Nothing, when it has no mesh in its state. Then its box is in the way (K1 0x005890f0).
    shape: Option<&'a Shape>,
    /// The box around it in all of its states, in the area.
    min: Vec3,
    max: Vec3,
}

impl Shapes {
    pub(crate) fn new(meshes: &Meshes) -> Self {
        let shape = |mesh: &Option<Arc<Walkmesh>>| mesh.as_deref().map(Shape::new);
        Self {
            doors: meshes.doors.iter().map(|states| states.each_ref().map(shape)).collect(),
            placeables: meshes.placeables.iter().map(shape).collect(),
        }
    }

    /// How a door or placeable stands in the way. A destroyed door doesn't, nor does something without any mesh.
    pub(super) fn thing(&self, object: &Object) -> Option<Thing<'_>> {
        let row = |appearance: i32| usize::try_from(appearance).ok();
        let (shapes, state, bearing) = if let Some(door) = object.door() {
            let shapes = self.doors.get(row(door.appearance)?).filter(|_| door.leaf() != Leaf::Destroyed)?;
            (shapes.as_slice(), door.leaf() as usize, door.bearing)
        } else {
            let placeable = object.placeable()?;
            let shape = self.placeables.get(row(placeable.appearance)?)?;
            (std::slice::from_ref(shape), 0, placeable.bearing)
        };
        let stand = Stand { position: object.position(), axis: Vec2::from_angle(bearing) };
        let boxes = shapes.iter().flatten().filter_map(|shape| shape.faces.bounds());
        let boxes = boxes.map(|(min, max)| stand.around(min, max));
        let (min, max) = boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        Some(Thing { stand, shape: shapes[state].as_ref(), min, max })
    }
}

impl Shape {
    fn new(mesh: &Walkmesh) -> Self {
        let corners = |vertices: [u32; 3]| vertices.map(|vertex| mesh.vertices[vertex as usize] + mesh.position);
        let faces = (0..).zip(&mesh.faces).map(|(number, face)| Face { number, corners: corners(face.vertices) });
        Self { faces: Faces::new(faces.collect()) }
    }
}

impl Stand {
    fn turned(self, point: Vec2) -> Vec2 {
        self.axis * point.x + self.axis.perp() * point.y
    }

    /// The place in the area of a point that belongs to the object.
    fn place(self, point: Vec3) -> Vec3 {
        self.position + self.turned(point.truncate()).extend(point.z)
    }

    /// The same the other way round.
    fn relative(self, place: Vec2) -> Vec2 {
        let from = place - self.position.truncate();
        Vec2::new(self.axis.dot(from), self.axis.perp_dot(from))
    }

    /// The box in the area around a box that belongs to the object.
    fn around(self, min: Vec3, max: Vec3) -> (Vec3, Vec3) {
        let (middle, half) = ((min + max) * 0.5, (max - min) * 0.5);
        let axis = self.axis.abs();
        let half = Vec3::new(axis.x * half.x + axis.y * half.y, axis.y * half.x + axis.x * half.y, half.z);
        let middle = self.place(middle);
        (middle - half, middle + half)
    }
}

impl Thing<'_> {
    /// Whether its box is where a body goes. The box is that of the way, with the body's radius around it.
    pub fn is_near(&self, min: Vec3, max: Vec3) -> bool {
        min.x <= self.max.x
            && max.x >= self.min.x
            && min.y <= self.max.y
            && max.y >= self.min.y
            && min.z <= self.max.z
            && max.z >= self.min.z
    }

    /// Whether it stops a body on its way between two heights.
    pub fn stops(&self, from: Vec2, to: Vec3, radius: f32, low: f32, high: f32) -> bool {
        let Some(shape) = self.shape else { return true };
        self.sweep(from, to, radius, low, high).is_some_and(|sweep| sweep.is_stopped(&shape.faces))
    }

    /// Where it stops a body, and how far on its way.
    pub fn contact(&self, from: Vec2, to: Vec3, radius: f32, low: f32, high: f32) -> Option<(f32, Contact)> {
        let (along, contact) = self.sweep(from, to, radius, low, high)?.contact(&self.shape?.faces)?;
        let place = |point: Vec2| self.stand.place(point.extend(0.0)).truncate();
        let contact = match contact {
            Contact::Wall { place: point, normal } => {
                Contact::Wall { place: place(point), normal: self.stand.turned(normal) }
            }
            Contact::Corner(corner) => Contact::Corner(place(corner)),
            Contact::Inside => Contact::Inside,
        };
        Some((along, contact))
    }

    /// The way as the thing sees it.
    fn sweep(&self, from: Vec2, to: Vec3, radius: f32, low: f32, high: f32) -> Option<Sweep> {
        let height = self.stand.position.z;
        let end = self.stand.relative(to.truncate()).extend(to.z - height);
        Sweep::new(self.stand.relative(from), end, radius, low - height, high - height)
    }
}
