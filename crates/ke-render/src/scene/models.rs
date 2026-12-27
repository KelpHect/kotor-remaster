use std::collections::HashMap;
use std::sync::Arc;

use ke_assets::{Assets, Caster, Handle, Model as Asset, State};
use ke_gpu::{Buffer, ViewIndex};
use ke_math::Vec4;

use super::loader::Loader;
use super::materials::{Materials, Paint};
use super::textures::Textures;
use crate::RenderError;
use crate::rows::{Table, rows};

/// The models that are on the graphics card.
#[derive(Debug)]
pub(crate) struct Models {
    loaded: HashMap<Handle<Asset>, Arc<Loaded>>,
    pub(crate) meshes: Table<MeshRow>,
}

/// A model on the graphics card.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) asset: Arc<Asset>,
    /// The row of its first mesh in the table of meshes. The others follow.
    pub(crate) first_mesh: u32,
    /// The row of its first mesh's material. The others follow.
    pub(crate) first_material: u32,
    /// Where the vertices and the triangles of its casters lie in its buffer.
    pub(crate) casters: Vec<[u32; 2]>,
    geometry: Buffer,
}

rows! {
    /// The triangles of a mesh. `Mesh` in `scene.hlsli`.
    pub(crate) struct MeshRow {
        /// The buffer of its model.
        geometry: ViewIndex,
        positions: u32,
        surfaces: u32,
        lightmap: u32,
        tangents: u32,
        pulls: u32,
        meshlets: u32,
        triangles: u32,
        sphere: Vec4,
    }
}

impl Loaded {
    /// The buffer with its triangles.
    pub(crate) fn geometry(&self) -> ViewIndex {
        self.geometry.read_view()
    }
}

/// Adds the vertices and triangles of a caster to the data of its model, and says where they are. `Face` in
/// `shadows/volume.ms.hlsl` is one of the triangles.
fn write_caster(caster: &Caster, data: &mut Vec<u8>) -> [u32; 2] {
    data.resize(data.len().next_multiple_of(4), 0);
    let positions = data.len() as u32;
    data.extend(caster.positions.iter().flat_map(|at| at.to_array()).flat_map(f32::to_le_bytes));
    let faces = data.len() as u32;
    for face in &caster.faces {
        data.extend(face.normal.extend(face.distance).to_array().iter().flat_map(|value| value.to_le_bytes()));
        let neighbours = face.neighbours.map(|neighbour| neighbour.unwrap_or(u16::MAX));
        data.extend(face.vertices.into_iter().chain(neighbours).flat_map(u16::to_le_bytes));
    }
    [positions, faces]
}

impl Models {
    pub(crate) fn new() -> Self {
        Self { loaded: HashMap::new(), meshes: Table::new("meshes") }
    }

    /// The model, once it is loaded.
    pub(crate) fn get(&self, handle: Handle<Asset>) -> Option<&Arc<Loaded>> {
        self.loaded.get(&handle)
    }

    /// Brings a model up to date with its asset. One that is missing or broken isn't there, as in the original.
    pub(crate) fn update(
        &mut self,
        handle: Handle<Asset>,
        assets: &Assets,
        materials: &mut Materials,
        textures: &Textures,
        loader: &mut Loader,
    ) -> Result<(), RenderError> {
        let State::Ready(asset) = assets.get(handle) else {
            self.forget(handle, materials);
            return Ok(());
        };
        let mut data = match assets.take_data(handle) {
            Some(data) => data,
            // Without data it is the one that is here already, or a model that has no triangles, as many effects.
            None if !asset.meshes.is_empty() => return Ok(()),
            None if self.get(handle).is_some_and(|loaded| Arc::ptr_eq(&loaded.asset, &asset)) => return Ok(()),
            None => Vec::new(),
        };
        self.forget(handle, materials);
        let casters = asset.casters.iter().map(|caster| write_caster(caster, &mut data)).collect();
        // A model without triangles has no data, but every buffer has some bytes.
        let geometry = loader.buffer(&assets.name(handle), if data.is_empty() { &[0; 4] } else { &data })?;
        const NONE: u32 = u32::MAX;
        let rows = asset.meshes.iter().map(|mesh| MeshRow {
            geometry: geometry.read_view(),
            positions: mesh.geometry.positions,
            surfaces: mesh.geometry.surfaces,
            lightmap: mesh.geometry.lightmap.unwrap_or(NONE),
            tangents: mesh.geometry.tangents.unwrap_or(NONE),
            pulls: mesh.geometry.pulls.or(mesh.geometry.constraints).unwrap_or(NONE),
            meshlets: mesh.geometry.meshlets,
            triangles: mesh.geometry.triangles,
            sphere: mesh.bounds.center().extend(mesh.bounds.radius),
        });
        let first_mesh = self.meshes.take(rows);
        let first_material = materials.add(&asset, &Paint::default(), assets, textures);
        self.loaded.insert(handle, Arc::new(Loaded { asset, first_mesh, first_material, casters, geometry }));
        Ok(())
    }

    fn forget(&mut self, handle: Handle<Asset>, materials: &mut Materials) {
        if let Some(model) = self.loaded.remove(&handle) {
            let count = model.asset.meshes.len() as u32;
            self.meshes.give_back(model.first_mesh, count);
            materials.remove(model.first_material, count);
        }
    }
}
