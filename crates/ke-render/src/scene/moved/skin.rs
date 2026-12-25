use ke_gpu::{ComputeDesc, Device, Pipeline, UploadSlice, ViewIndex, shader_data};
use ke_graph::{Commands, Frame};
use ke_math::{Affine3, Vec4};

use super::VertexRange;
use crate::RenderError;
use crate::shaders::scene::moved::SKIN_CS;

/// The skins of a frame.
#[derive(Debug)]
pub(super) struct Skins {
    pipeline: Pipeline,
    jobs: Vec<Job>,
    places: Vec<[Vec4; 3]>,
}

#[derive(Clone, Copy, Debug)]
struct Job {
    mesh: u32,
    vertices: VertexRange,
    first_place: u32,
    places: u32,
}

/// The skins of a frame with their bones on the graphics card.
#[derive(Debug)]
pub(super) struct PreparedSkins {
    pipeline: Pipeline,
    jobs: Vec<Job>,
    places: Option<UploadSlice>,
}

shader_data! {
    /// `Push` in `skin.cs.hlsl`.
    struct Push {
        mesh: u32,
        vertices: u32,
        target: ViewIndex,
        first_vertex: u32,
        places: ViewIndex,
        first_place: u32,
        count: u32,
    }
}

impl Skins {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = device.create_compute_pipeline(&ComputeDesc { name: "skin", shader: &SKIN_CS })?;
        Ok(Self { pipeline, jobs: Vec::new(), places: Vec::new() })
    }

    pub(super) fn clear(&mut self) {
        self.jobs.clear();
        self.places.clear();
    }

    pub(super) fn add(&mut self, mesh: u32, vertices: VertexRange, places: impl Iterator<Item = Affine3>) {
        let first_place = self.places.len() as u32;
        self.places.extend(places.map(|place| place.to_rows().map(Vec4::from_array)));
        let places = self.places.len() as u32 - first_place;
        self.jobs.push(Job { mesh, vertices, first_place, places });
    }

    pub(super) fn prepare(&self, frame: &Frame<'_>) -> Result<PreparedSkins, RenderError> {
        let numbers = self.places.as_flattened().iter().flat_map(|row| row.to_array());
        let bytes: Vec<u8> = numbers.flat_map(f32::to_le_bytes).collect();
        let places = if bytes.is_empty() { None } else { Some(frame.upload(&bytes)?) };
        Ok(PreparedSkins { pipeline: self.pipeline.clone(), jobs: self.jobs.clone(), places })
    }
}

impl PreparedSkins {
    /// Moves the vertices into the buffer that `target` shows.
    pub(super) fn record(self, commands: &mut Commands<'_>, target: ViewIndex) {
        /// The bytes of a place: three rows of four numbers.
        const PLACE: u32 = 48;
        let Some(places) = self.places else { return };
        commands.pipeline(&self.pipeline);
        for Job { mesh, vertices, first_place, places: count } in self.jobs {
            commands.push(&Push {
                mesh,
                vertices: vertices.count,
                target,
                first_vertex: vertices.first,
                places: places.buffer().read_view(),
                first_place: places.offset() as u32 + first_place * PLACE,
                count,
            });
            commands.dispatch([vertices.count.div_ceil(64), 1, 1]);
        }
    }
}
