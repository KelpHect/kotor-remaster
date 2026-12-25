use ke_gpu::{BlendMode, DepthTest, Device, MeshDesc, Pipeline};
use ke_graph::{Contents, Frame};

use super::Stage;
use super::pieces::BlendedState;
use super::targets::Targets;
use crate::RenderError;
use crate::scene::Tasks;
use crate::shaders::classic::SURFACE_AS;
use crate::shaders::remaster::{BLENDED_PS, SURFACE_MS};

/// Draws the parts of models that let something shine through, each with its light, the farthest first.
#[derive(Debug)]
pub(crate) struct Blended {
    one_sided: Pipeline,
    two_sided: Pipeline,
}

impl Blended {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |two_sided| {
            device.create_mesh_pipeline(&MeshDesc {
                name: "blended",
                amplification: Some(&SURFACE_AS),
                mesh: &SURFACE_MS,
                pixel: Some(&BLENDED_PS),
                colors: &[Targets::PICTURE, Targets::MOTION],
                depth_format: Some(Targets::DEPTH),
                depth: DepthTest::ReadOnly,
                blend: BlendMode::Premultiplied,
                two_sided,
            })
        };
        Ok(Self { one_sided: pipeline(false)?, two_sided: pipeline(true)? })
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        pieces: &Tasks<BlendedState>,
    ) -> Result<(), RenderError> {
        if pieces.is_empty() {
            return Ok(());
        }
        let tasks = pieces.send(frame)?;
        let mut pass = frame.pass("blended");
        stage.tables.read_in(&mut pass);
        pass.constants(&stage.constants());
        pass.color(stage.targets.picture, Contents::Keep);
        pass.color(stage.targets.motion, Contents::Keep);
        pass.test_depth(stage.targets.depth);
        let (one_sided, two_sided) = (self.one_sided.clone(), self.two_sided.clone());
        pass.record(move |commands| {
            tasks.draw(commands, |state| if state.is_two_sided { two_sided.clone() } else { one_sided.clone() });
        });
        Ok(())
    }
}
