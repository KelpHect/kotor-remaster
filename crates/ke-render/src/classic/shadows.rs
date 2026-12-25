use ke_gpu::{BlendMode, DepthTest, Device, Format, MeshDesc, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame};
use ke_math::Vec3;

use super::{COLOR, DEPTH};
use crate::RenderError;
use crate::rows::Row as _;
use crate::scene::{Canvas, CasterRow, Shadows as Thrown};
use crate::shaders::classic::{SHADOW_MS, SHADOW_PS, SHADOW_VOLUME_MS, SHADOW_VOLUME_PS};

/// Draws the shadows of characters and things.
///
/// Every caster has a volume of darkness behind it. For each pixel the sides of the volumes are counted that lie behind it:
/// if more are entered than left there, it is in the dark. The original counts them in the stencil buffer (K1 0x00451a50),
/// here they have a texture, so that depth needs no stencil.
#[derive(Debug)]
pub(super) struct Shadows {
    volumes: Pipeline,
    circle: Pipeline,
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

    struct Circle {
        counts: ViewIndex,
        middle: Vec3,
        radius: f32,
        darkness: f32,
    }
}

/// How the counts are stored.
const COUNTS: Format = Format::R16Float;

/// How many triangles a mesh shader group looks at: `FACES` in `shadow_volume.ms.hlsl`.
const FACES: u32 = 21;

impl Shadows {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let volumes = device.create_mesh_pipeline(&MeshDesc {
            name: "shadow volumes",
            amplification: None,
            mesh: &SHADOW_VOLUME_MS,
            pixel: Some(&SHADOW_VOLUME_PS),
            colors: &[COUNTS],
            depth_format: Some(DEPTH),
            depth: DepthTest::Behind,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        })?;
        let circle = device.create_mesh_pipeline(&MeshDesc {
            name: "shadows",
            amplification: None,
            mesh: &SHADOW_MS,
            pixel: Some(&SHADOW_PS),
            colors: &[COLOR],
            depth_format: None,
            depth: DepthTest::Off,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        })?;
        Ok(Self { volumes, circle })
    }

    /// Darkens what is in the picture already.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        shadows: &Thrown,
    ) -> Result<(), RenderError> {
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
        let counts = frame.texture("shadow volumes", COUNTS, frame.drawing());
        let pipeline = self.volumes.clone();
        let mut pass = frame.pass("shadow volumes");
        pass.constants(&canvas.view.constants());
        pass.color(counts, Contents::Clear([0.0; 4]));
        pass.test_depth(canvas.depth);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&volumes);
            commands.dispatch_mesh([groups, 1, 1]);
        });

        let pipeline = self.circle.clone();
        let Thrown { middle, radius, darkness, .. } = *shadows;
        let mut pass = frame.pass("shadows");
        let circle = Circle { counts: pass.read(counts), middle, radius, darkness };
        pass.constants(&canvas.view.constants());
        pass.color(canvas.color, Contents::Keep);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&circle);
            commands.dispatch_mesh([1, 1, 1]);
        });
        Ok(())
    }
}
