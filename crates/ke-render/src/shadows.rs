//! The shadows of characters and things, for both looks.
//!
//! Every caster has a volume of darkness behind it. For each pixel the sides of the volumes are counted that lie behind it:
//! if more are entered than left there, it is in the dark. The original counts them in the stencil buffer (K1 0x00451a50),
//! here they have a texture, so that depth needs no stencil.

use ke_gpu::{BlendMode, DepthTest, Device, Format, MeshDesc, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame, Pass, TextureId};
use ke_math::Vec3;

use crate::RenderError;
use crate::rows::Row as _;
use crate::scene::{CasterRow, Shadows};
use crate::shaders::shadows::{VOLUME_MS, VOLUME_PS};

/// Counts how many volumes of darkness each pixel is in.
#[derive(Debug)]
pub(crate) struct ShadowVolumes(Pipeline);

/// What the edges of shadows are like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShadowEdges {
    Hard,
    Soft,
}

shader_data! {
    struct Volumes {
        casters: ViewIndex,
        first_caster: u32,
        tasks: ViewIndex,
        first_task: u32,
        reach: f32,
        lamp: Vec3,
        bottom: f32,
    }
}

/// How the counts are stored.
const COUNTS: Format = Format::R16Float;

/// How many triangles a mesh shader group looks at: `FACES` in `volume.ms.hlsl`.
const FACES: u32 = 21;

impl ShadowVolumes {
    pub(crate) fn new(device: &Device, depth: Format, samples: u8) -> Result<Self, RenderError> {
        let volumes = MeshDesc {
            name: "shadow volumes",
            amplification: None,
            mesh: &VOLUME_MS,
            pixel: Some(&VOLUME_PS),
            colors: &[COUNTS],
            depth_format: Some(depth),
            depth: DepthTest::Behind,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        };
        Ok(Self(device.create_multisampled_pipeline(&volumes, samples)?))
    }

    /// Returns the counts: a pixel with more than half of one is in the dark. `see` gives the pass the camera in `b2`.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        shadows: &Shadows,
        depth: TextureId<'f>,
        see: &dyn Fn(&mut Pass<'_, 'f>),
    ) -> Result<TextureId<'f>, RenderError> {
        let mut rows = vec![0; shadows.casters.len() * CasterRow::SIZE];
        let mut tasks: Vec<u8> = Vec::new();
        for ((number, (caster, faces)), bytes) in
            (0_u32..).zip(&shadows.casters).zip(rows.as_chunks_mut::<{ CasterRow::SIZE }>().0)
        {
            caster.write(bytes);
            for first in (0..*faces).step_by(FACES as usize) {
                let count = (faces - first).min(FACES);
                tasks.extend([number, first | count << 24].iter().flat_map(|word| word.to_le_bytes()));
            }
        }
        let (rows, groups) = (frame.upload(&rows)?, tasks.len() as u32 / 8);
        let tasks = frame.upload(&tasks)?;
        let volumes = Volumes {
            casters: rows.buffer().read_view(),
            first_caster: rows.offset() as u32,
            tasks: tasks.buffer().read_view(),
            first_task: tasks.offset() as u32,
            reach: shadows.reach,
            lamp: shadows.lamp,
            bottom: shadows.bottom,
        };
        let counts = frame.texture("shadow volumes", COUNTS, frame.shape_of(depth));
        let pipeline = self.0.clone();
        let mut pass = frame.pass("shadow volumes");
        see(&mut pass);
        pass.color(counts, Contents::Clear([0.0; 4]));
        pass.test_depth(depth);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&volumes);
            commands.dispatch_mesh([groups, 1, 1]);
        });
        Ok(counts)
    }
}
