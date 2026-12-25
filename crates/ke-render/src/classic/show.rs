use ke_gpu::{BlendMode, Device, Format, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame, TextureId, fullscreen_pipeline};

use crate::RenderError;
use crate::shaders::classic::SHOW_PS;

/// Puts the finished picture on the display.
#[derive(Debug)]
pub(super) struct Show(Pipeline);

shader_data! {
    struct Push {
        picture: ViewIndex,
    }
}

impl Show {
    pub(super) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self(fullscreen_pipeline(device, "show", &SHOW_PS, &[output], BlendMode::Opaque)?))
    }

    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>, output: TextureId<'f>) {
        let mut pass = frame.pass("show");
        let push = Push { picture: pass.read(picture) };
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.0, &push);
    }
}
