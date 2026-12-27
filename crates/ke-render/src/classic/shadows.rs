use ke_gpu::{BlendMode, DepthTest, Device, MeshDesc, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame, Pass};
use ke_math::Vec3;

use super::soft_shadows::SoftShadows;
use super::{COLOR, DEPTH};
use crate::RenderError;
use crate::scene::{Canvas, Shadows as Thrown};
use crate::shaders::classic::{SHADOW_MS, SHADOW_PS, SHADOW_SMOOTH_PS};
use crate::shadows::{ShadowEdges, ShadowVolumes};

/// Draws the shadows of characters and things, as dark as a circle on the ground says (K1 0x00451a50).
#[derive(Debug)]
pub(super) struct Shadows {
    volumes: ShadowVolumes,
    circle: Pipeline,
    /// The same into a picture of its own, for soft edges.
    circle_alone: Pipeline,
    soft: SoftShadows,
}

shader_data! {
    struct Circle {
        counts: ViewIndex,
        middle: Vec3,
        radius: f32,
        darkness: f32,
    }
}

impl Shadows {
    pub(super) fn new(device: &Device, samples: u8) -> Result<Self, RenderError> {
        let circle = MeshDesc {
            name: "shadows",
            amplification: None,
            mesh: &SHADOW_MS,
            pixel: Some(if samples > 1 { &SHADOW_SMOOTH_PS } else { &SHADOW_PS }),
            colors: &[COLOR],
            depth_format: None,
            depth: DepthTest::Off,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        };
        Ok(Self {
            volumes: ShadowVolumes::new(device, DEPTH, samples)?,
            circle: device.create_multisampled_pipeline(&circle, samples)?,
            circle_alone: device.create_mesh_pipeline(&circle)?,
            soft: SoftShadows::new(device, samples)?,
        })
    }

    /// Darkens what is in the picture already. The edges can be soft.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        shadows: &Thrown,
        edges: ShadowEdges,
    ) -> Result<(), RenderError> {
        let see = |pass: &mut Pass<'_, 'f>| pass.constants(&canvas.view.constants());
        let counts = self.volumes.add(frame, shadows, canvas.depth, &see)?;
        let is_soft = edges == ShadowEdges::Soft;
        let target = if is_soft { frame.texture("hard shadows", COLOR, frame.drawing()) } else { canvas.color };
        let pipeline = if is_soft { &self.circle_alone } else { &self.circle }.clone();
        let Thrown { middle, radius, darkness, .. } = *shadows;
        let mut pass = frame.pass("shadows");
        let circle = Circle { counts: pass.read(counts), middle, radius, darkness };
        pass.constants(&canvas.view.constants());
        pass.color(target, if is_soft { Contents::Clear([0.0; 4]) } else { Contents::Keep });
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&circle);
            commands.dispatch_mesh([1, 1, 1]);
        });
        if is_soft {
            self.soft.add(frame, target, canvas.color);
        }
        Ok(())
    }
}
