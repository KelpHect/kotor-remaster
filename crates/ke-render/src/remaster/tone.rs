use ke_gpu::{
    BlendMode, Device, Filter, Format, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, ViewIndex, shader_data,
};
use ke_graph::{Contents, Frame, TextureId, fullscreen_pipeline};

use super::{Antialiasing, RemasterSettings};
use crate::RenderError;
use crate::shaders::remaster::TONE_PS;
use crate::sky::GlareFrame;

/// Turns light into what the display shows. The output may be larger than the picture.
#[derive(Debug)]
pub(crate) struct Tone {
    pipeline: Pipeline,
    ends: SamplerIndex,
}

shader_data! {
    struct Push {
        picture: ViewIndex,
        bloom: ViewIndex,
        ends: SamplerIndex,
        exposure: f32,
        bloom_share: f32,
        sharpness: f32,
    }
}

impl Tone {
    pub(super) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            pipeline: fullscreen_pipeline(device, "tone", &TONE_PS, &[output], BlendMode::Opaque)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
        })
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        picture: TextureId<'f>,
        bloom: TextureId<'f>,
        glare: &GlareFrame<'f>,
        settings: &RemasterSettings,
        output: TextureId<'f>,
    ) {
        let mut pass = frame.pass("tone");
        let push = Push {
            picture: pass.read(picture),
            bloom: pass.read(bloom),
            ends: self.ends,
            exposure: settings.exposure.exp2(),
            bloom_share: settings.bloom,
            // Without anti-aliasing, edges are sharper than they should be already.
            sharpness: if settings.antialiasing == Antialiasing::Off { 0.0 } else { settings.sharpness },
        };
        let glare = glare.read_in(&mut pass);
        pass.constants(&glare);
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.pipeline, &push);
    }
}
