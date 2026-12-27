use ke_gpu::{BlendMode, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame, TextureId, fullscreen_pipeline};

use super::COLOR;
use crate::RenderError;
use crate::shaders::classic::SMOOTH_PS;

/// Makes an ordinary picture of one with several samples in each pixel, which smooths the edges.
#[derive(Debug)]
pub(super) struct Smooth(Pipeline);

shader_data! {
    struct Push {
        picture: ViewIndex,
    }
}

impl Smooth {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(fullscreen_pipeline(device, "smooth", &SMOOTH_PS, &[COLOR], BlendMode::Opaque)?))
    }

    /// The picture as it is when it has only one sample.
    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>) -> TextureId<'f> {
        if frame.shape_of(picture).samples == 1 {
            return picture;
        }
        let smooth = frame.texture("smooth picture", COLOR, frame.size_of(picture));
        let mut pass = frame.pass("smooth");
        let push = Push { picture: pass.read(picture) };
        pass.color(smooth, Contents::Replace);
        pass.fullscreen(&self.0, &push);
        smooth
    }
}
