use ke_gpu::{ComputeDesc, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::Frame;

use super::{WaterAround, WaterFrame};
use crate::RenderError;
use crate::remaster::{Stage, ViewConstants};
use crate::shaders::water::WET_CS;

/// Wets the ground where waves have washed over it, before light falls on it.
#[derive(Debug)]
pub(super) struct WetGround(Pipeline);

shader_data! {
    struct Constants { view: ViewConstants, water: WaterAround }
    struct Push { albedo: ViewIndex, normal: ViewIndex, matter: ViewIndex, depth: ViewIndex }
}

impl WetGround {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_compute_pipeline(&ComputeDesc { name: "water: wet ground", shader: &WET_CS })?))
    }

    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, stage: &Stage<'_, 'f>, water: &WaterFrame<'f>) {
        let size = frame.size_of(stage.targets.picture);
        let mut pass = frame.pass("water: wet ground");
        let push = Push {
            albedo: pass.modify(stage.targets.albedo),
            normal: pass.modify(stage.targets.normal),
            matter: pass.modify(stage.targets.matter),
            depth: pass.read(stage.targets.depth),
        };
        let water = water.read_in(&mut pass);
        pass.constants(&Constants { view: stage.view.constants(), water });
        pass.dispatch(&self.0, &push, size.groups(8));
    }
}
