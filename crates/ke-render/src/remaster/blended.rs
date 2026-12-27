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
    /// By [`BlendedState::number`].
    pipelines: Vec<Pipeline>,
}

impl BlendedState {
    const ALL: [Self; 4] = [
        Self { hides: false, is_two_sided: false },
        Self { hides: false, is_two_sided: true },
        Self { hides: true, is_two_sided: false },
        Self { hides: true, is_two_sided: true },
    ];

    fn number(self) -> usize {
        usize::from(self.hides) * 2 + usize::from(self.is_two_sided)
    }
}

impl Blended {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |state: BlendedState| {
            device.create_mesh_pipeline(&MeshDesc {
                name: "blended",
                amplification: Some(&SURFACE_AS),
                mesh: &SURFACE_MS,
                pixel: Some(&BLENDED_PS),
                colors: &[Targets::PICTURE, Targets::MOTION, Targets::MASK],
                depth_format: Some(Targets::DEPTH),
                depth: if state.hides { DepthTest::Write } else { DepthTest::ReadOnly },
                blend: BlendMode::Premultiplied,
                two_sided: state.is_two_sided,
            })
        };
        Ok(Self { pipelines: BlendedState::ALL.into_iter().map(pipeline).collect::<Result<_, _>>()? })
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
        stage.read_in(&mut pass);
        pass.color(stage.targets.picture, Contents::Keep);
        pass.color(stage.targets.motion, Contents::Keep);
        pass.color(stage.targets.mask, Contents::Keep);
        pass.depth(stage.targets.depth, Contents::Keep);
        let pipelines = self.pipelines.clone();
        pass.record(move |commands| tasks.draw(commands, |state| pipelines[state.number()].clone()));
        Ok(())
    }
}
