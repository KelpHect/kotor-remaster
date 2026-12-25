use ke_gpu::{ComputeDesc, Device, Pipeline, ViewIndex, shader_data};
use ke_graph::{Extent, Frame, TextureId};

use crate::RenderError;
use crate::shaders::remaster::MIXING_CS;

/// Holds the picture as colours are stored, while something is mixed with it.
///
/// The original mixes and adds stored colours, and what is see-through was painted for that. Mixed as light, dark things
/// would hide too little, and what is added to something bright would hardly show.
#[derive(Debug)]
pub(crate) struct Mixing(Pipeline);

shader_data! {
    struct Push {
        picture: ViewIndex,
        size: Extent,
        starts: bool,
    }
}

impl Mixing {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_compute_pipeline(&ComputeDesc { name: "mixing", shader: &MIXING_CS })?))
    }

    /// From here on, the picture holds stored colours. Those of lamps are above 1.
    pub(super) fn start<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>) {
        self.add(frame, picture, true);
    }

    /// From here on, the picture holds light again.
    pub(super) fn end<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>) {
        self.add(frame, picture, false);
    }

    fn add<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>, starts: bool) {
        let size = frame.size_of(picture);
        let mut pass = frame.pass(if starts { "mixing: start" } else { "mixing: end" });
        let push = Push { picture: pass.modify(picture), size, starts };
        pass.dispatch(&self.0, &push, size.groups(8));
    }
}
