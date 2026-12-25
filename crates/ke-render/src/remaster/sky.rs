use ke_gpu::{BlendMode, DepthTest, Device, MeshDesc, Pipeline};
use ke_graph::{Contents, Frame};

use super::Stage;
use super::targets::Targets;
use crate::RenderError;
use crate::scene::Tasks;
use crate::shaders::classic::SURFACE_AS;
use crate::shaders::remaster::{SKY_PS, SURFACE_MS};

/// Draws the sky of an area behind everything solid. It leaves no depth, so whoever reads 0 there knows that it is the sky.
#[derive(Debug)]
pub(crate) struct Sky(Pipeline);

impl Sky {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_mesh_pipeline(&MeshDesc {
            name: "sky",
            amplification: Some(&SURFACE_AS),
            mesh: &SURFACE_MS,
            pixel: Some(&SKY_PS),
            colors: &[Targets::PICTURE, Targets::MOTION],
            depth_format: Some(Targets::DEPTH),
            depth: DepthTest::ReadOnly,
            blend: BlendMode::Premultiplied,
            two_sided: false,
        })?))
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        pieces: &Tasks<()>,
    ) -> Result<(), RenderError> {
        if pieces.is_empty() {
            return Ok(());
        }
        let tasks = pieces.send(frame)?;
        let mut pass = frame.pass("sky");
        stage.tables.read_in(&mut pass);
        pass.constants(&stage.constants());
        pass.color(stage.targets.picture, Contents::Keep);
        pass.color(stage.targets.motion, Contents::Keep);
        pass.test_depth(stage.targets.depth);
        let pipeline = self.0.clone();
        pass.record(move |commands| tasks.draw(commands, |()| pipeline.clone()));
        Ok(())
    }
}
