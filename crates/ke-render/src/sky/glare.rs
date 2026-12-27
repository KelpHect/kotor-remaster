use ke_gpu::{ComputeDesc, Device, Format, Pipeline, TextureUsage, ViewIndex, shader_data};
use ke_graph::{Extent, Frame, History, Kept, Pass, TextureId};
use ke_math::{Vec2, Vec4};

use super::HeavenFrame;
use crate::RenderError;
use crate::remaster::{FrameView, Targets};
use crate::shaders::sky::MEASURE_CS;

/// Finds out how much of the suns can be seen, for the glare that a lens makes of them.
///
/// The glare isn't made from the bright pixels of the picture, as the light around lamps is: a sun is a few pixels of forty
/// thousand, so each leaf that moves before one of them would flicker over the whole picture.
#[derive(Debug)]
pub(crate) struct Glare {
    pipeline: Pipeline,
    measured: History,
    seconds: f32,
}

/// The glare in a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlareFrame<'f> {
    measured: Option<TextureId<'f>>,
    places: [Vec4; 2],
    angles: Vec2,
    strength: f32,
}

shader_data! {
    /// `Glare` in `glare.hlsli`.
    pub(crate) struct GlareConstants {
        places: [Vec4; 2],
        angles: Vec2,
        strength: f32,
        measured: ViewIndex,
    }

    struct Constants {
        glare: GlareConstants,
        lights: [Vec4; 2],
    }

    struct Push {
        picture: ViewIndex,
        depth: ViewIndex,
        before: ViewIndex,
        target: ViewIndex,
        size: Extent,
        seconds: f32,
    }
}

/// Two suns, the eye, and one that nobody uses.
const MEASURED: Extent = Extent::new(4, 1);

impl Glare {
    pub(crate) fn new(device: &Device) -> Result<Self, RenderError> {
        let usage = TextureUsage::SAMPLED | TextureUsage::STORAGE;
        Ok(Self {
            pipeline: device.create_compute_pipeline(&ComputeDesc { name: "sky: glare", shader: &MEASURE_CS })?,
            measured: History::new("glare", Format::Rgba16Float, usage),
            seconds: 0.0,
        })
    }

    /// Looks at the finished picture. `seconds` is the time of the effects, and `strength` is 1 for a good lens.
    pub(crate) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        heaven: Option<&HeavenFrame<'f>>,
        view: &FrameView,
        targets: &Targets<'f>,
        (seconds, strength): (f32, f32),
    ) -> Result<GlareFrame<'f>, RenderError> {
        let passed = (seconds - std::mem::replace(&mut self.seconds, seconds)).clamp(0.0, 1.0);
        let size = view.size();
        let pixel = view.pixel();
        let angles = Vec2::new(size.width as f32 * pixel, size.height as f32 * pixel);
        let mut glare = GlareFrame { measured: None, places: [Vec4::ZERO; 2], angles, strength };
        let Some(heaven) = heaven else { return Ok(glare) };
        let suns = [0, 1].map(|index| (heaven.sources[index], heaven.arriving[index]));
        glare.places = suns.map(|(sun, _)| {
            let place = view.place_of(sun.way);
            place.map_or(Vec4::ZERO, |place| Vec4::new(place.x, place.y, sun.radius, 1.0))
        });
        let lights = suns.map(|(_, light)| light.extend(0.0));
        let Kept { before, now } = self.measured.next(frame, MEASURED)?;
        let mut pass = frame.pass("sky: glare");
        let push = Push {
            picture: pass.read(targets.picture),
            depth: pass.read(targets.depth),
            before: before.map_or(ViewIndex::NONE, |before| pass.read(before)),
            target: pass.write(now),
            size,
            seconds: passed,
        };
        pass.constants(&Constants { glare: glare.constants(ViewIndex::NONE), lights });
        pass.dispatch(&self.pipeline, &push, [1, 1, 1]);
        glare.measured = Some(now);
        Ok(glare)
    }
}

impl<'f> GlareFrame<'f> {
    fn constants(&self, measured: ViewIndex) -> GlareConstants {
        let Self { places, angles, strength, .. } = *self;
        GlareConstants { places, angles, strength, measured }
    }

    /// Lets the shaders of a pass add the glare: `glare_at` and `eye_at` in `glare.hlsli`.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> GlareConstants {
        let measured = self.measured.map_or(ViewIndex::NONE, |measured| pass.read(measured));
        self.constants(measured)
    }
}
