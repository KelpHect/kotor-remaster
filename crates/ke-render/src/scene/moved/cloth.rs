use ke_gpu::{ComputeDesc, Device, Pipeline, UploadSlice, ViewIndex, shader_data};
use ke_graph::{Commands, Frame};
use ke_math::{Affine3, Vec3, Vec4};

use super::VertexRange;
use crate::RenderError;
use crate::effects::Wind;
use crate::rows::{Row as _, rows};
use crate::shaders::scene::moved::CLOTH_CS;

/// Cloth and hair of a frame, which swing on springs (K1 0x00484290).
///
/// They swing in whole steps of the game, with the place and speed of every vertex on the graphics card, and are shown between
/// two of them.
#[derive(Debug)]
pub(super) struct Cloths {
    pipeline: Pipeline,
    cloths: Vec<Cloth>,
}

/// Cloth that swings.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cloth {
    /// Its row in the table of meshes.
    pub(crate) mesh: u32,
    pub(crate) vertices: VertexRange,
    /// Where its node was in the world the last time. Nothing swings yet when it wasn't there.
    pub(crate) before: Option<Affine3>,
    /// Where its node is after the last step that has to be made.
    pub(crate) now: Affine3,
    /// How many steps have to be made.
    pub(crate) steps: u32,
    /// Which part of the last step has gone by in the picture.
    pub(crate) fraction: f32,
    /// How far a loose vertex may go.
    pub(crate) displacement: f32,
    /// How hard the springs pull.
    pub(crate) tightness: f32,
    /// How quickly the swinging dies down.
    pub(crate) period: f32,
}

rows! {
    /// `Cloth` in `cloth.cs.hlsl`.
    struct ClothRow {
        /// From the space that the node had before the steps to the one that it has after them.
        carry: [Vec4; 3],
        /// How far the wind pushes a loose vertex in every step.
        wind: Vec3,
        steps: u32,
        /// 1 when it hangs down at first.
        starts: u32,
        fraction: f32,
        displacement: f32,
        tightness: f32,
        period: f32,
    }
}

/// The cloths of a frame on the graphics card.
#[derive(Debug)]
pub(super) struct PreparedCloths {
    pipeline: Pipeline,
    cloths: Vec<Cloth>,
    rows: Option<UploadSlice>,
}

shader_data! {
    /// `Push` in `cloth.cs.hlsl`.
    struct Push {
        mesh: u32,
        vertices: u32,
        target: ViewIndex,
        states: ViewIndex,
        first_vertex: u32,
        cloths: ViewIndex,
        cloth: u32,
    }
}

impl Cloths {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = device.create_compute_pipeline(&ComputeDesc { name: "cloth", shader: &CLOTH_CS })?;
        Ok(Self { pipeline, cloths: Vec::new() })
    }

    pub(super) fn clear(&mut self) {
        self.cloths.clear();
    }

    pub(super) fn add(&mut self, cloth: Cloth) {
        self.cloths.push(cloth);
    }

    pub(super) fn prepare(&self, frame: &Frame<'_>, wind: Option<&Wind>) -> Result<PreparedCloths, RenderError> {
        let mut bytes = vec![0; self.cloths.len() * ClothRow::SIZE];
        for (cloth, bytes) in self.cloths.iter().zip(bytes.as_chunks_mut::<{ ClothRow::SIZE }>().0) {
            cloth.row(wind).write(bytes);
        }
        let rows = if bytes.is_empty() { None } else { Some(frame.upload(&bytes)?) };
        Ok(PreparedCloths { pipeline: self.pipeline.clone(), cloths: self.cloths.clone(), rows })
    }
}

impl Cloth {
    fn row(&self, wind: Option<&Wind>) -> ClothRow {
        /// A node that has gone farther than this at once takes its cloth along, in metres.
        const JUMP: f32 = 5.0;
        /// How much farther the wind pushes cloth than it blows.
        const PUSH: f32 = 20.0;
        const STEP: f32 = 1.0 / 60.0;
        let to_node = self.now.inverse();
        let is_near = |before: &Affine3| before.translation.distance(self.now.translation) <= JUMP;
        let before = self.before.filter(is_near);
        let wind = wind.map_or(Vec3::ZERO, |wind| wind.during(self.now.translation, STEP) * PUSH);
        ClothRow {
            carry: before.map_or(Affine3::IDENTITY, |before| to_node * before).to_rows().map(Vec4::from_array),
            wind: to_node.transform_vector3(wind),
            steps: self.steps,
            starts: u32::from(before.is_none()),
            fraction: self.fraction,
            displacement: self.displacement,
            tightness: self.tightness,
            period: self.period,
        }
    }
}

impl PreparedCloths {
    /// Moves the vertices into the buffer that `target` shows, by what `states` remembers of them.
    pub(super) fn record(self, commands: &mut Commands<'_>, target: ViewIndex, states: ViewIndex) {
        let Some(rows) = self.rows else { return };
        commands.pipeline(&self.pipeline);
        for (number, Cloth { mesh, vertices, .. }) in (0_u32..).zip(self.cloths) {
            commands.push(&Push {
                mesh,
                vertices: vertices.count,
                target,
                states,
                first_vertex: vertices.first,
                cloths: rows.buffer().read_view(),
                cloth: rows.offset() as u32 + number * ClothRow::SIZE as u32,
            });
            commands.dispatch([vertices.count.div_ceil(64), 1, 1]);
        }
    }
}
