use ke_gpu::{BlendMode, DepthTest, Device, MeshDesc, Pipeline};
use ke_graph::{Contents, Frame};

use super::Stage;
use super::pieces::SolidState;
use super::targets::Targets;
use crate::RenderError;
use crate::scene::Tasks;
use crate::shaders::classic::SURFACE_AS;
use crate::shaders::remaster::{CUTOUT_PS, SOLID_PS, SURFACE_MS};

/// Draws what the solid surfaces are made of. The light comes later.
#[derive(Debug)]
pub(crate) struct Solid {
    /// By [`SolidState::number`].
    pipelines: Vec<Pipeline>,
}

impl SolidState {
    const ALL: [Self; 4] = [
        Self { has_holes: false, is_two_sided: false },
        Self { has_holes: false, is_two_sided: true },
        Self { has_holes: true, is_two_sided: false },
        Self { has_holes: true, is_two_sided: true },
    ];

    fn number(self) -> usize {
        usize::from(self.has_holes) * 2 + usize::from(self.is_two_sided)
    }
}

impl Solid {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |state: SolidState| {
            device.create_mesh_pipeline(&MeshDesc {
                name: "solid",
                amplification: Some(&SURFACE_AS),
                mesh: &SURFACE_MS,
                pixel: Some(if state.has_holes { &CUTOUT_PS } else { &SOLID_PS }),
                colors: &[
                    Targets::PICTURE,
                    Targets::ALBEDO,
                    Targets::NORMAL,
                    Targets::MATTER,
                    Targets::BAKED,
                    Targets::MOTION,
                ],
                depth_format: Some(Targets::DEPTH),
                depth: DepthTest::Write,
                blend: BlendMode::Opaque,
                two_sided: state.is_two_sided,
            })
        };
        Ok(Self { pipelines: SolidState::ALL.into_iter().map(pipeline).collect::<Result<_, _>>()? })
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        pieces: &Tasks<SolidState>,
    ) -> Result<(), RenderError> {
        let tasks = pieces.send(frame)?;
        let targets = stage.targets;
        let mut pass = frame.pass("solid");
        stage.tables.read_in(&mut pass);
        pass.constants(&stage.constants());
        pass.color(targets.picture, Contents::Clear(stage.light.background().extend(1.0).to_array()));
        // Nobody reads these where nothing solid is, but pixels without a value would let the tests of the graph complain.
        for target in [targets.albedo, targets.normal, targets.matter, targets.baked, targets.motion] {
            pass.color(target, Contents::Clear([0.0; 4]));
        }
        pass.depth(targets.depth, Contents::Clear(()));
        let pipelines = self.pipelines.clone();
        pass.record(move |commands| tasks.draw(commands, |state| pipelines[state.number()].clone()));
        Ok(())
    }
}
