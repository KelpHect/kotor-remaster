use ke_gpu::{
    BlendMode, Device, Filter, Format, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, ViewIndex, shader_data,
};
use ke_graph::{Contents, Frame, TextureId, fullscreen_pipeline};

use super::RemasterSettings;
use crate::RenderError;
use crate::shaders::remaster::TONE_PS;

/// Turns light into what the display shows. The output may be larger than the picture.
#[derive(Debug)]
pub(crate) struct Tone {
    pipeline: Pipeline,
    ends: SamplerIndex,
}

shader_data! {
    struct Push {
        picture: ViewIndex,
        ends: SamplerIndex,
        exposure: f32,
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
        settings: &RemasterSettings,
        output: TextureId<'f>,
    ) {
        let mut pass = frame.pass("tone");
        let push = Push { picture: pass.read(picture), ends: self.ends, exposure: settings.exposure.exp2() };
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.pipeline, &push);
    }
}
