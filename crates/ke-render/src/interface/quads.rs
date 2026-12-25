use ke_frame::{Blend, Filter, Quad, Rect};
use ke_gpu::{
    BlendMode, DepthTest, Device, Filter as Reading, Format, MeshDesc, Outside, Pipeline, SamplerDesc, SamplerIndex,
    Sampling, ViewIndex, shader_data,
};
use ke_graph::{Contents, Frame, TextureId};
use ke_math::{Vec2, Vec4};

use crate::RenderError;
use crate::rows::{Row as _, rows};
use crate::shaders::interface::{QUADS_MS, QUADS_PS};

/// Draws rectangles with pictures, letters or a plain colour, each over those before it.
#[derive(Debug)]
pub(super) struct Quads {
    pipeline: Pipeline,
    linear: SamplerIndex,
    nearest: SamplerIndex,
}

rows! {
    /// `Quad` in `quads.hlsli`.
    pub(super) struct QuadRow {
        /// The places of the corners on the display, two in each.
        corners: [Vec4; 2],
        /// Where they lie in the picture.
        uv: [Vec4; 2],
        /// Two corners of what may be drawn.
        clip: Vec4,
        /// `ViewIndex::NONE` for a plain colour.
        picture: ViewIndex,
        /// How the picture is read, or `SHARP`, or `STAGE`.
        sampler: u32,
        /// Red, green, blue and alpha, a byte each.
        color: u32,
        /// 1 when it covers what is behind it, and 0 when it is added.
        covers: f32,
    }
}

shader_data! {
    struct Push {
        rows: ViewIndex,
        first_byte: u32,
        count: u32,
        /// The picture for the row that says `STAGE`.
        stage: ViewIndex,
        size: Vec2,
    }
}

/// Stands for [`Filter::Sharp`] in the place of a sampler: `SHARP` in `quads.hlsli`.
const SHARP: u32 = u32::MAX;

/// Stands in the place of a sampler for the picture of a stage, which is there only for this frame: `STAGE` in
/// `quads.hlsli`.
const STAGE: u32 = u32::MAX - 1;

/// How many quads a mesh shader group makes: `GROUP` in `quads.hlsli`.
const GROUP: u32 = 64;

impl Quads {
    pub(super) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        let pipeline = device.create_mesh_pipeline(&MeshDesc {
            name: "interface",
            amplification: None,
            mesh: &QUADS_MS,
            pixel: Some(&QUADS_PS),
            colors: &[output],
            depth_format: None,
            depth: DepthTest::Off,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        })?;
        let sampler =
            |filter| device.sampler(SamplerDesc { filter, outside: [Outside::Clamp; 2], sampling: Sampling::Value });
        Ok(Self { pipeline, linear: sampler(Reading::Linear)?, nearest: sampler(Reading::Nearest)? })
    }

    /// A quad with a texture of the games, whose first row is the lowest one of the picture.
    pub(super) fn row(&self, quad: &Quad, picture: ViewIndex) -> QuadRow {
        let pair = |a: Vec2, b: Vec2| Vec4::new(a.x, a.y, b.x, b.y);
        let [a, b, c, d] = quad.corners;
        let [uv_a, uv_b, uv_c, uv_d] = quad.uv.map(|corner| Vec2::new(corner.x, 1.0 - corner.y));
        QuadRow {
            corners: [pair(a, b), pair(c, d)],
            uv: [pair(uv_a, uv_b), pair(uv_c, uv_d)],
            clip: pair(quad.clip.min, quad.clip.max),
            picture,
            sampler: match quad.filter {
                Filter::Linear => self.linear.raw(),
                Filter::Nearest => self.nearest.raw(),
                Filter::Sharp => SHARP,
            },
            color: u32::from_le_bytes(quad.color),
            covers: if quad.blend == Blend::Add { 0.0 } else { 1.0 },
        }
    }

    /// The picture of a stage, whose `place` has whole numbers.
    pub(super) fn stage(place: &Rect, clip: &Rect) -> QuadRow {
        let pair = |a: Vec2, b: Vec2| Vec4::new(a.x, a.y, b.x, b.y);
        let Rect { min, max } = *place;
        QuadRow {
            corners: [pair(min, Vec2::new(max.x, min.y)), pair(max, Vec2::new(min.x, max.y))],
            uv: [Vec4::ZERO; 2],
            clip: pair(clip.min, clip.max),
            picture: ViewIndex::NONE,
            sampler: STAGE,
            color: u32::MAX,
            covers: 1.0,
        }
    }

    /// Draws the rows over `output`. Mesh shader groups keep the order: what an earlier one makes lies below. `stages` has
    /// the rows of stages with their pictures.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        rows: &[QuadRow],
        stages: &[(usize, TextureId<'f>)],
        output: TextureId<'f>,
        contents: Contents<[f32; 4]>,
    ) -> Result<(), RenderError> {
        if rows.is_empty() {
            if contents != Contents::Keep {
                let mut pass = frame.pass("interface");
                pass.color(output, contents);
                // To Direct3D, starting no shaders at all is a mistake.
                pass.record(|_| ());
            }
            return Ok(());
        }
        let mut bytes = vec![0; rows.len() * QuadRow::SIZE];
        for (row, bytes) in rows.iter().zip(bytes.as_chunks_mut::<{ QuadRow::SIZE }>().0) {
            row.write(bytes);
        }
        let memory = frame.upload(&bytes)?;
        let size = frame.size_of(output);
        let push = Push {
            rows: memory.buffer().read_view(),
            first_byte: memory.offset() as u32,
            count: 0,
            stage: ViewIndex::NONE,
            size: Vec2::new(size.width as f32, size.height as f32),
        };
        let pipeline = self.pipeline.clone();
        let mut pass = frame.pass("interface");
        pass.color(output, contents);
        // Every stage starts a new run, because a run has the picture of only one.
        let mut runs = vec![(0, ViewIndex::NONE)];
        runs.extend(stages.iter().map(|(row, picture)| (*row, pass.read(*picture))));
        let ends: Vec<usize> = runs.iter().skip(1).map(|(first, _)| *first).chain([rows.len()]).collect();
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            for ((first, stage), end) in runs.into_iter().zip(ends).filter(|((first, _), end)| end > first) {
                let (count, first_byte) = ((end - first) as u32, push.first_byte + (first * QuadRow::SIZE) as u32);
                commands.push(&Push { first_byte, count, stage, ..push });
                commands.dispatch_mesh([count.div_ceil(GROUP), 1, 1]);
            }
        });
        Ok(())
    }
}
