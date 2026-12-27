use ke_gpu::{ComputeDesc, Device, Format, Pipeline, SamplerIndex, TextureUsage, ViewIndex, shader_data};
use ke_graph::{Extent, Frame, History, Kept, TextureId};

use super::view::Past;
use super::{FrameView, Targets};
use crate::RenderError;
use crate::shaders::remaster::TEMPORAL_CS;

/// Smooths edges and small details with what the frames before have shown of the same things, and brings a small drawing to
/// the size of the display.
#[derive(Debug)]
pub(crate) struct Temporal {
    pipeline: Pipeline,
    ends: SamplerIndex,
    /// The picture as light, and how many samples each of its pixels has gathered.
    gathered: History,
}

shader_data! {
    struct Push {
        picture: ViewIndex,
        depth: ViewIndex,
        motion: ViewIndex,
        mask: ViewIndex,
        before: ViewIndex,
        depth_before: ViewIndex,
        now: ViewIndex,
        ends: SamplerIndex,
        size: Extent,
    }
}

impl Temporal {
    pub(super) fn new(device: &Device, ends: SamplerIndex) -> Result<Self, RenderError> {
        Ok(Self {
            pipeline: device.create_compute_pipeline(&ComputeDesc { name: "temporal", shader: &TEMPORAL_CS })?,
            ends,
            gathered: History::new(
                "smooth picture",
                Format::Rgba16Float,
                TextureUsage::SAMPLED | TextureUsage::STORAGE,
            ),
        })
    }

    /// Adds the pass that makes a smooth picture of the size of the display. The view must be one that gathers.
    pub(super) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        view: &FrameView,
        targets: &Targets<'f>,
        past: Past,
    ) -> Result<TextureId<'f>, RenderError> {
        if past == Past::Another {
            self.gathered.forget();
        }
        let size = frame.display();
        let Kept { before, now } = self.gathered.next(frame, size)?;
        let mut pass = frame.pass("temporal");
        let push = Push {
            picture: pass.read(targets.picture),
            depth: pass.read(targets.depth),
            motion: pass.read(targets.motion),
            mask: pass.read(targets.mask),
            before: before.map_or(ViewIndex::NONE, |before| pass.read(before)),
            depth_before: targets.depth_before.map_or(ViewIndex::NONE, |before| pass.read(before)),
            now: pass.write(now),
            ends: self.ends,
            size,
        };
        pass.constants(&view.constants());
        pass.dispatch(&self.pipeline, &push, size.groups(8));
        Ok(now)
    }
}
