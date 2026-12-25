use std::sync::Arc;

use ke_anim::{Moment, Pose, Skeleton};
use ke_assets::{Assets, Handle, Hold, MeshKind, Model, Priority, Rig};
use ke_math::{Affine3, Vec3, Vec4};

use super::models::{Loaded, Models};
use super::rigs::Rigs;
use crate::rows::{Table, rows};

/// A model that stands in the world, with the rows that its meshes have in the table of parts.
#[derive(Debug)]
pub(crate) struct Figure {
    model: Hold<Model>,
    rig: Handle<Rig>,
    /// What there is of it on the graphics card, once it is loaded.
    body: Option<Body>,
    place: Affine3,
    /// The place in the last frame.
    place_before: Affine3,
    /// Its row in the table of lights.
    lights: u32,
}

/// The loaded part of a [`Figure`].
#[derive(Debug)]
struct Body {
    model: Arc<Loaded>,
    skeleton: Arc<Skeleton>,
    /// The row of its first mesh in the table of parts. The others follow.
    first_part: u32,
    /// Where its nodes are, in the space of the model.
    nodes: Vec<Affine3>,
}

/// A mesh of a figure that can be drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FigurePart<'a> {
    /// Its row in the table of parts.
    pub(crate) part: u32,
    /// Its row in the table of materials.
    pub(crate) material: u32,
    pub(crate) mesh: &'a ke_assets::Mesh,
}

rows! {
    /// Triangles with one material somewhere in the world: `Part` in `scene.hlsli`.
    pub(crate) struct PartRow {
        world: [Vec4; 3],
        world_before: [Vec4; 3],
        glow: Vec3,
        alpha: f32,
        mesh: u32,
        material: u32,
        lights: u32,
    }
}

impl Figure {
    pub(crate) fn new(assets: &Assets, model: &str, place: Affine3, lights: u32) -> Self {
        let (rig, model) = (assets.handle(model), assets.hold(assets.handle(model), Priority::Now));
        Self { model, rig, body: None, place, place_before: place, lights }
    }

    /// Its nodes and clips, once they are loaded.
    pub(crate) fn skeleton(&self) -> Option<&Arc<Skeleton>> {
        self.body.as_ref().map(|body| &body.skeleton)
    }

    /// Where it stands.
    pub(crate) fn place(&self) -> Affine3 {
        self.place
    }

    /// Moves it. Has to be called for every frame, so that it knows where it was in the last one.
    pub(crate) fn put(&mut self, place: Affine3, parts: &mut Table<PartRow>) {
        self.place_before = std::mem::replace(&mut self.place, place);
        self.write(parts);
    }

    /// Takes in that its model was loaded, changed or went away.
    pub(crate) fn update(&mut self, models: &Models, rigs: &mut Rigs, assets: &Assets, parts: &mut Table<PartRow>) {
        let there = models.get(self.model.handle()).zip(rigs.get(self.rig, assets));
        let is_known = match (&self.body, &there) {
            (Some(body), Some((model, skeleton))) => {
                Arc::ptr_eq(&body.model, model) && Arc::ptr_eq(&body.skeleton, skeleton)
            }
            (body, there) => body.is_none() && there.is_none(),
        };
        if is_known {
            return;
        }
        self.leave(parts);
        self.body = there.map(|(model, skeleton)| {
            let mut nodes = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
            Pose::new(&skeleton, &[], None, Moment::default()).places(&mut nodes);
            let rows = model.asset.meshes.iter().enumerate().map(|(index, mesh)| PartRow {
                world: [Vec4::ZERO; 3],
                world_before: [Vec4::ZERO; 3],
                glow: mesh.material.self_illumination,
                alpha: mesh.material.alpha,
                mesh: model.first_mesh + index as u32,
                material: model.first_material + index as u32,
                lights: self.lights,
            });
            Body { model: model.clone(), skeleton, first_part: parts.take(rows), nodes }
        });
        self.write(parts);
    }

    /// Gives its rows back.
    pub(crate) fn leave(&mut self, parts: &mut Table<PartRow>) {
        if let Some(body) = self.body.take() {
            parts.give_back(body.first_part, body.model.asset.meshes.len() as u32);
        }
    }

    /// Its meshes, in the order in which the original draws them: that of the nodes (K1 0x00473ea0). The blades of
    /// lightsabers aren't among them, because their trails change their form.
    pub(crate) fn parts(&self) -> impl Iterator<Item = FigurePart<'_>> {
        self.body.iter().flat_map(|body| {
            let meshes = body.model.asset.meshes.iter().enumerate();
            meshes.filter(|(_, mesh)| !matches!(mesh.kind, MeshKind::LightsaberBlade(_))).map(|(index, mesh)| {
                FigurePart {
                    part: body.first_part + index as u32,
                    material: body.model.first_material + index as u32,
                    mesh,
                }
            })
        })
    }

    fn write(&self, parts: &mut Table<PartRow>) {
        let Some(body) = &self.body else { return };
        for (row, mesh) in (body.first_part..).zip(&body.model.asset.meshes) {
            let node = body.nodes[mesh.node as usize];
            let rows = |place: Affine3| (place * node).to_rows().map(Vec4::from_array);
            let (world, world_before) = (rows(self.place), rows(self.place_before));
            parts.set(row, PartRow { world, world_before, ..*parts.get(row) });
        }
    }
}
