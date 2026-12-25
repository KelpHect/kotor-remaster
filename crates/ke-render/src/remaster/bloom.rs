use ke_gpu::{
    ComputeDesc, Device, Filter, Format, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, ViewIndex, shader_data,
};
use ke_graph::{Extent, Frame, TextureId};

use crate::RenderError;
use crate::shaders::remaster::{BLOOM_DOWN_CS, BLOOM_UP_CS};

/// Spreads the light of lamps and glints, as a lens does.
#[derive(Debug)]
pub(crate) struct Bloom {
    down: Pipeline,
    up: Pipeline,
    ends: SamplerIndex,
}

shader_data! {
    struct DownPush {
        from: ViewIndex,
        to: ViewIndex,
        size: Extent,
        ends: SamplerIndex,
        /// Whether this is the first step, which takes only what is brighter than a white wall.
        is_first: bool,
        exposure: f32,
    }

    struct UpPush {
        from: ViewIndex,
        to: ViewIndex,
        size: Extent,
        ends: SamplerIndex,
    }
}

/// How often the picture is halved. The light of a lamp reaches about a sixth of its height.
const LEVELS: u32 = 6;
const FORMAT: Format = Format::Rg11B10Float;

impl Bloom {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |name, shader| device.create_compute_pipeline(&ComputeDesc { name, shader });
        Ok(Self {
            down: pipeline("bloom: down", &BLOOM_DOWN_CS)?,
            up: pipeline("bloom: up", &BLOOM_UP_CS)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
        })
    }

    /// Adds the passes that make a texture of half the size with the light that is to be added to the picture.
    pub(super) fn add<'f>(&self, frame: &mut Frame<'f>, picture: TextureId<'f>, exposure: f32) -> TextureId<'f> {
        let whole = frame.size_of(picture);
        let sizes: Vec<Extent> = (1..=LEVELS).map(|level| whole.divided_by(1 << level)).collect();
        let mut levels = Vec::with_capacity(sizes.len());
        let mut from = picture;
        for (level, size) in (0..).zip(&sizes) {
            let to = frame.texture(("bloom", level), FORMAT, *size);
            let mut pass = frame.pass(("bloom: down", level));
            let push = DownPush {
                from: pass.read(from),
                to: pass.write(to),
                size: *size,
                ends: self.ends,
                is_first: level == 0,
                exposure,
            };
            pass.dispatch(&self.down, &push, size.groups(8));
            levels.push(to);
            from = to;
        }
        for level in (0..levels.len() - 1).rev() {
            let size = sizes[level];
            let mut pass = frame.pass(("bloom: up", level as u32));
            let push =
                UpPush { from: pass.read(levels[level + 1]), to: pass.modify(levels[level]), size, ends: self.ends };
            pass.dispatch(&self.up, &push, size.groups(8));
        }
        levels[0]
    }
}
