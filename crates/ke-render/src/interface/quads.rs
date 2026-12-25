use ke_frame::{Blend, Filter, Quad};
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
        /// How the picture is read, or `SHARP`.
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
        size: Vec2,
    }
}

/// Stands for [`Filter::Sharp`] in the place of a sampler: `SHARP` in `quads.hlsli`.
const SHARP: u32 = u32::MAX;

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

    /// Draws the rows over `output`. Mesh shader groups keep the order: what an earlier one makes lies below.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        rows: &[QuadRow],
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
            count: rows.len() as u32,
            size: Vec2::new(size.width as f32, size.height as f32),
        };
        let pipeline = self.pipeline.clone();
        let mut pass = frame.pass("interface");
        pass.color(output, contents);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&push);
            commands.dispatch_mesh([push.count.div_ceil(GROUP), 1, 1]);
        });
        Ok(())
    }
}
