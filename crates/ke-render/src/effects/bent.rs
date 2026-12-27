use ke_gpu::{
    BlendMode, DepthTest, Device, Filter, Format, MeshDesc, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling,
};
use ke_graph::{Contents, Frame, TextureId};

use super::Onto;
use crate::RenderError;
use crate::scene::{Scene, SceneTables, Tasks};
use crate::shaders::classic::{SURFACE_AS, SURFACE_MS};
use crate::shaders::effects::BENT_PS;

/// Lets the picture bend behind those who hide, and doesn't show them (K1 0x004503a0, 0x004331d0).
#[derive(Debug)]
pub(crate) struct Bent {
    pipeline: Pipeline,
    /// How the picture is stored.
    format: Format,
    ends: SamplerIndex,
}

impl Bent {
    pub(crate) fn new(device: &Device, picture: Format, depth: Format, samples: u8) -> Result<Self, RenderError> {
        let pipeline = MeshDesc {
            name: "bent",
            amplification: Some(&SURFACE_AS),
            mesh: &SURFACE_MS,
            pixel: Some(&BENT_PS),
            colors: &[picture],
            depth_format: Some(depth),
            depth: DepthTest::ReadOnly,
            blend: BlendMode::Opaque,
            two_sided: true,
        };
        let pipeline = device.create_multisampled_pipeline(&pipeline, samples)?;
        let ends = device.sampler(SamplerDesc {
            filter: Filter::Linear,
            outside: [Outside::Clamp; 2],
            sampling: Sampling::Value,
        })?;
        Ok(Self { pipeline, format: picture, ends })
    }

    /// Adds the passes for everybody in the scene who hides. Everything else is in the picture before. When that has several
    /// samples in each pixel, `behind` is the same picture with one.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        onto: &Onto<'_, 'f>,
        scene: &Scene,
        tables: &SceneTables<'f>,
        behind: Option<TextureId<'f>>,
    ) -> Result<(), RenderError> {
        let mut tasks = Tasks::default();
        scene.bent_pieces().iter().for_each(|piece| tasks.add(piece, ()));
        if tasks.is_empty() {
            return Ok(());
        }
        let behind = behind.unwrap_or_else(|| self.copy(frame, onto.targets[0]));

        let tasks = tasks.send(frame)?;
        let mut pass = frame.pass("bent");
        tables.read_in(&mut pass);
        onto.begin(&mut pass);
        pass.test_depth(onto.depth);
        let more = [pass.read(behind).raw(), self.ends.raw()];
        let pipeline = self.pipeline.clone();
        pass.record(move |commands| tasks.draw_with(commands, |()| pipeline.clone(), more));
        Ok(())
    }

    fn copy<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>) -> TextureId<'f> {
        let behind = frame.texture("picture behind who hides", self.format, frame.size_of(picture));
        let mut copy = frame.pass("copy picture");
        copy.copy_from(picture);
        copy.copy_to(behind, Contents::Replace);
        copy.record(move |commands| commands.copy_texture(picture, behind));
        behind
    }
}
