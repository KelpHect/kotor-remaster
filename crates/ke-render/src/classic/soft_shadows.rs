use ke_gpu::{
    BlendMode, Device, Filter, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, ViewIndex, shader_data,
};
use ke_graph::{Contents, Extent, Frame, TextureId, fullscreen_pipeline, multisampled_fullscreen_pipeline};

use super::COLOR;
use crate::RenderError;
use crate::shaders::classic::{SHADOW_SOFT_PS, SHADOW_SOFTEN_PS};

/// Gives shadows soft edges, as the option for them does (K1 0x0042d9a0).
#[derive(Debug)]
pub(super) struct SoftShadows {
    soften: Pipeline,
    show: Pipeline,
    ends: SamplerIndex,
}

shader_data! {
    struct Push {
        shadows: ViewIndex,
        ends: SamplerIndex,
    }
}

/// The original softens them in a picture of this size, whatever the display has. `SIZE` in `shadow_soften.ps.hlsl`.
const SIZE: Extent = Extent::new(512, 512);

impl SoftShadows {
    pub(super) fn new(device: &Device, samples: u8) -> Result<Self, RenderError> {
        let blend = BlendMode::Premultiplied;
        Ok(Self {
            soften: fullscreen_pipeline(device, "soften shadows", &SHADOW_SOFTEN_PS, &[COLOR], BlendMode::Opaque)?,
            show: multisampled_fullscreen_pipeline(device, "soft shadows", &SHADOW_SOFT_PS, &[COLOR], blend, samples)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
        })
    }

    /// Darkens `picture` with a picture of hard shadows, whose colours are multiplied with their alpha.
    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, shadows: TextureId<'f>, picture: TextureId<'f>) {
        let soft = frame.texture("soft shadows", COLOR, SIZE);
        let mut pass = frame.pass("soften shadows");
        let push = Push { shadows: pass.read(shadows), ends: self.ends };
        pass.color(soft, Contents::Replace);
        pass.fullscreen(&self.soften, &push);
        let mut pass = frame.pass("soft shadows");
        let push = Push { shadows: pass.read(soft), ends: self.ends };
        pass.color(picture, Contents::Keep);
        pass.fullscreen(&self.show, &push);
    }
}
