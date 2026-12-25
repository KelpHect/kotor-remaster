use std::sync::Arc;

use ke_formats::{ResId, ResRef, ResType, Walkmesh};
use ke_math::{Quat, Vec3};

use super::Object;
use crate::content::Content;
use crate::door::Leaf;

/// The walkmeshes of all kinds of doors and placeables, by their rows in `genericdoors.2da` and `placeables.2da`.
#[derive(Debug)]
pub(crate) struct Meshes {
    /// One for each way in which a door can stand but destroyed.
    pub doors: Vec<[Option<Arc<Walkmesh>>; 3]>,
    pub placeables: Vec<Option<Arc<Walkmesh>>>,
}

impl Meshes {
    pub(crate) fn new(content: &Content) -> Self {
        let models = |table: &str| -> Vec<String> {
            let Some(table) = content.table(table) else { return Vec::new() };
            let column = table.column("modelname");
            (0..table.rows()).map(|row| table.text(row, column).unwrap_or_default().to_owned()).collect()
        };
        let mesh = |name: &str, kind: ResType| content.get(ResId::new(ResRef::new(name)?, kind)).cloned();
        // The files of a door have the number of its state behind the name of its model (K1 0x005ce0e0).
        let doors = models("genericdoors").into_iter();
        let placeables = models("placeables").into_iter();
        Self {
            doors: doors.map(|model| [0, 1, 2].map(|state| mesh(&format!("{model}{state}"), ResType::DWK))).collect(),
            placeables: placeables.map(|model| mesh(&model, ResType::PWK)).collect(),
        }
    }
}

/// The walkmesh of a door or placeable where it stands. Every face of it stops creatures, whatever its surface is.
#[derive(Clone, Copy, Debug)]
pub struct Solid<'a> {
    /// The mesh. Its places are relative to the object.
    pub mesh: &'a Walkmesh,
    position: Vec3,
    rotation: Quat,
}

impl<'a> Solid<'a> {
    /// What of an object is solid: a door as it stands at the moment, or a placeable. A hole is not, nor is anything
    /// without a walkmesh.
    pub fn of(object: &Object, content: &'a Content) -> Option<Self> {
        if let Some(door) = object.door() {
            return if door.is_hole() { None } else { Self::of_door(object, door.leaf(), content) };
        }
        let placeable = object.placeable()?;
        let mesh = content.meshes().placeables.get(usize::try_from(placeable.appearance).ok()?)?.as_deref()?;
        Some(Self::new(mesh, object.position(), placeable.bearing))
    }

    /// A door as it is when it stands in this way.
    pub fn of_door(object: &Object, leaf: Leaf, content: &'a Content) -> Option<Self> {
        let door = object.door()?;
        let meshes = content.meshes().doors.get(usize::try_from(door.appearance).ok()?)?;
        let mesh = meshes.get(leaf as usize)?.as_deref()?;
        Some(Self::new(mesh, object.position(), door.bearing))
    }

    fn new(mesh: &'a Walkmesh, position: Vec3, bearing: f32) -> Self {
        Self { mesh, position, rotation: Quat::from_rotation_z(bearing) }
    }

    /// A place of the mesh, in the area (K1 0x00596aa0).
    pub fn to_area(&self, place: Vec3) -> Vec3 {
        self.rotation.mul_vec3(self.mesh.position + place) + self.position
    }

    /// A place of the area, relative to the mesh (K1 0x00596a00).
    pub fn to_mesh(&self, place: Vec3) -> Vec3 {
        self.rotation.inverse().mul_vec3(place - self.position) - self.mesh.position
    }

    /// Where creatures stand to use it, in the area.
    pub fn use_points(&self) -> [Vec3; 2] {
        self.mesh.use_points.map(|point| self.to_area(point))
    }
}
