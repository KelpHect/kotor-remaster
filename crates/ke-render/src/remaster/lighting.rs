use ke_gpu::{ComputeDesc, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::Frame;

use super::Stage;
use crate::RenderError;
use crate::shaders::remaster::LIGHT_CS;

/// Lights the solid surfaces.
#[derive(Debug)]
pub(crate) struct Lighting(Pipeline);

shader_data! {
    struct Push {
        picture: ViewIndex,
        albedo: ViewIndex,
        normal: ViewIndex,
        matter: ViewIndex,
        baked: ViewIndex,
        depth: ViewIndex,
    }
}

impl Lighting {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_compute_pipeline(&ComputeDesc { name: "light", shader: &LIGHT_CS })?))
    }

    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, stage: &Stage<'_, 'f>) {
        let targets = stage.targets;
        let size = frame.size_of(targets.picture);
        let mut pass = frame.pass("light");
        let push = Push {
            picture: pass.modify(targets.picture),
            albedo: pass.read(targets.albedo),
            normal: pass.read(targets.normal),
            matter: pass.read(targets.matter),
            baked: pass.read(targets.baked),
            depth: pass.read(targets.depth),
        };
        pass.constants(&stage.constants());
        pass.dispatch(&self.0, &push, size.groups(8));
    }
}
