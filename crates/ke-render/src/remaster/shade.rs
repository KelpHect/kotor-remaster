use ke_gpu::{Device, ViewIndex};
use ke_graph::{Frame, Pass, TextureId};
use ke_math::Vec3;

use super::{Stage, Targets};
use crate::RenderError;
use crate::scene::Shadows;
use crate::shadows::{ShadowEdges, ShadowVolumes};

/// Finds where characters and things throw their shadows. They are as dark as in Classic, but they take away light, so
/// lamps in the ground go on shining.
#[derive(Debug)]
pub(crate) struct ShadePass(ShadowVolumes);

/// The shadows in a picture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shade<'f> {
    counts: TextureId<'f>,
    middle: Vec3,
    radius: f32,
    darkness: f32,
    edges: ShadowEdges,
}

ke_gpu::shader_data! {
    /// `Shade` in `light.cs.hlsl`.
    pub(crate) struct ShadeConstants {
        middle: Vec3,
        radius: f32,
        counts: ViewIndex,
        darkness: f32,
        taps: u32,
        apart: f32,
    }
}

impl ShadePass {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(ShadowVolumes::new(device, Targets::DEPTH, 1)?))
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        shadows: &Shadows,
        edges: ShadowEdges,
    ) -> Result<Shade<'f>, RenderError> {
        let see = |pass: &mut Pass<'_, 'f>| stage.read_in(pass);
        let counts = self.0.add(frame, shadows, stage.targets.depth, &see)?;
        let Shadows { middle, radius, darkness, .. } = *shadows;
        Ok(Shade { counts, middle, radius, darkness, edges })
    }
}

impl<'f> Shade<'f> {
    /// Lets the shader of a pass darken things in a picture of this height.
    pub(super) fn read_in(&self, pass: &mut Pass<'_, 'f>, height: u32) -> ShadeConstants {
        let Self { counts, middle, radius, darkness, edges } = *self;
        let (taps, apart) = match edges {
            ShadowEdges::Hard => (1, 0.5),
            // As wide as in the original, which softens them in a picture that is 512 pixels high.
            ShadowEdges::Soft => (2, (height as f32 / 512.0).max(1.0)),
        };
        ShadeConstants { middle, radius, counts: pass.read(counts), darkness, taps, apart }
    }
}

impl Default for ShadeConstants {
    /// No shadow anywhere.
    fn default() -> Self {
        Self { middle: Vec3::ZERO, radius: 1.0, counts: ViewIndex::NONE, darkness: 0.0, taps: 0, apart: 0.0 }
    }
}
