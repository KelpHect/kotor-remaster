use ke_gpu::{ComputeDesc, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::Frame;

use super::Stage;
use crate::RenderError;
use crate::shaders::remaster::FOG_CS;

/// Lays the fog of the area over the solid surfaces. What is drawn later asks for its own with
/// `fog_share` and `through_fog`.
#[derive(Debug)]
pub(crate) struct FogPass(Pipeline);

shader_data! {
    struct Push {
        picture: ViewIndex,
        depth: ViewIndex,
        matter: ViewIndex,
    }
}

impl FogPass {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_compute_pipeline(&ComputeDesc { name: "fog", shader: &FOG_CS })?))
    }

    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, stage: &Stage<'_, 'f>) {
        if !stage.light.has_fog() {
            return;
        }
        let size = frame.size_of(stage.targets.picture);
        let mut pass = frame.pass("fog");
        let push = Push {
            picture: pass.modify(stage.targets.picture),
            depth: pass.read(stage.targets.depth),
            matter: pass.read(stage.targets.matter),
        };
        stage.read_in(&mut pass);
        pass.dispatch(&self.0, &push, size.groups(8));
    }
}
