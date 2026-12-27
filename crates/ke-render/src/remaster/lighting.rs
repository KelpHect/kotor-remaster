use ke_gpu::{ComputeDesc, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::Frame;

use super::shade::{Shade, ShadeConstants};
use super::{LightConstants, Stage, ViewConstants};
use crate::RenderError;
use crate::shaders::remaster::LIGHT_CS;
use crate::water::{WaterAround, WaterFrame};

/// Lights the solid surfaces.
#[derive(Debug)]
pub(crate) struct Lighting(Pipeline);

shader_data! {
    struct Constants {
        view: ViewConstants,
        light: LightConstants,
        water: WaterAround,
        shade: ShadeConstants,
    }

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

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        water: Option<&WaterFrame<'f>>,
        shade: Option<Shade<'f>>,
    ) {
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
        let water = water.map(|water| water.read_in(&mut pass)).unwrap_or_default();
        let shade = shade.map(|shade| shade.read_in(&mut pass, size.height)).unwrap_or_default();
        let light = stage.light.read_in(&mut pass);
        pass.constants(&Constants { view: stage.view.constants(), light, water, shade });
        pass.dispatch(&self.0, &push, size.groups(8));
    }
}
