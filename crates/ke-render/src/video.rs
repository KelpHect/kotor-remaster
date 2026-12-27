use ke_frame::VideoEffect;
use ke_gpu::{BlendMode, Device, Format, Pipeline, Texture, TextureDesc, TextureUsage, ViewIndex, shader_data};
use ke_graph::{Contents, Extent, Frame, TextureId, fullscreen_pipeline};
use ke_math::{Vec3, Vec4};

use crate::shaders::video::{BLUR_PS, VIDEO_PS};
use crate::{RenderError, Shot};

/// Changes the whole picture before the screens are drawn over it: everything blurs with speed, or somebody sees it through a
/// camera (K1 0x00437520, 0x004361f0).
///
/// It works on colours as they are stored, so both looks can use it.
#[derive(Debug)]
pub(crate) struct Video {
    device: Device,
    blur: Pipeline,
    video: Pipeline,
    past: Option<Past>,
}

/// What is left of the pictures before.
#[derive(Debug)]
struct Past {
    /// The last picture and the one before, in turns.
    pictures: [Texture; 2],
    /// Which of them is the last one.
    last: usize,
    /// When that was, in the seconds of [`Shot::seconds`].
    seconds: f32,
}

shader_data! {
    /// `Push` in `blur.ps.hlsl`.
    struct Blur {
        picture: ViewIndex,
        last: ViewIndex,
        rest: f32,
    }

    /// `Push` in `video.ps.hlsl`.
    struct Seen {
        picture: ViewIndex,
    }

    /// `Video` in `video.ps.hlsl`.
    struct VideoConstants {
        colors: [Vec4; 3],
        lines: u32,
        seed: u32,
    }
}

/// How the blurred pictures are stored. With 8 bits the last traces of a picture would never go away.
const BLURRED: Format = Format::Rgba16Float;

impl Video {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            device: device.clone(),
            blur: fullscreen_pipeline(device, "blur", &BLUR_PS, &[BLURRED], BlendMode::Opaque)?,
            video: fullscreen_pipeline(device, "video", &VIDEO_PS, &[output], BlendMode::Opaque)?,
            past: None,
        })
    }

    /// Whether a shot needs it, or a picture of which this share is left in the next one.
    pub(crate) fn changes(shot: &Shot<'_>, blur: Option<f32>) -> bool {
        blur.is_some() || shot.after.video.is_some_and(|video| video.colours.is_some() || video.has_scan_lines)
    }

    /// Lets go of the pictures before, once nothing blurs any more.
    pub(crate) fn forget(&mut self) {
        self.past = None;
    }

    /// Adds the passes that fill `output` with what becomes of `picture`.
    pub(crate) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        shot: &Shot<'_>,
        blur: Option<f32>,
        mut picture: TextureId<'f>,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        match blur {
            Some(share) => picture = self.add_blur(frame, share, shot.seconds, picture)?,
            None => self.forget(),
        }
        let video = shot.after.video.unwrap_or_default();
        let mut pass = frame.pass("video");
        let seen = Seen { picture: pass.read(picture) };
        pass.constants(&VideoConstants {
            colors: color_rows(&video).map(|row| row.extend(0.0)),
            lines: video.has_scan_lines.into(),
            // The original throws the dice for the lines again in every picture (K1 0x00462800).
            seed: shot.after.step as u32,
        });
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.video, &seen);
        Ok(())
    }

    /// Adds the pass that mixes a picture with the ones before, and returns the result.
    fn add_blur<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        share: f32,
        seconds: f32,
        picture: TextureId<'f>,
    ) -> Result<TextureId<'f>, RenderError> {
        let size = frame.size_of(picture);
        let fits = |past: &Past| Extent::new(past.pictures[0].width(), past.pictures[0].height()) == size;
        let old = self.past.take().filter(fits);
        // The share is meant for sixty pictures in a second. The first one has nothing behind it.
        let rest = old.as_ref().map_or(0.0, |past| share.powf((seconds - past.seconds).max(0.0) * 60.0));
        let past = match old {
            Some(past) => past,
            None => Past { pictures: [self.make(size)?, self.make(size)?], last: 0, seconds },
        };
        let next = 1 - past.last;
        let target = frame.import_texture("blurred", &past.pictures[next]);
        let last = frame.import_texture("blurred before", &past.pictures[past.last]);
        let mut pass = frame.pass("blur");
        let push = Blur {
            picture: pass.read(picture),
            last: if rest > 0.0 { pass.read(last) } else { ViewIndex::NONE },
            rest,
        };
        pass.color(target, Contents::Replace);
        pass.fullscreen(&self.blur, &push);
        self.past = Some(Past { last: next, seconds, ..past });
        Ok(target)
    }

    fn make(&self, size: Extent) -> Result<Texture, RenderError> {
        Ok(self.device.create_texture(&TextureDesc {
            name: "blurred",
            format: BLURRED,
            width: size.width,
            height: size.height,
            usage: TextureUsage::SAMPLED | TextureUsage::RENDER_TARGET,
            ..Default::default()
        })?)
    }
}

/// How much of red, green and blue goes into each of them. Without a wish for other colours each stays what it is.
fn color_rows(video: &VideoEffect) -> [Vec3; 3] {
    /// How bright the three are to the eye (K1 0x004343d0).
    const GREY: Vec3 = Vec3::new(0.3086, 0.6094, 0.0820);
    let (scale, colorful) = video.colours.unwrap_or((Vec3::ONE, 1.0));
    let row = |own: Vec3, scale: f32| ((GREY * (1.0 - colorful) + own * colorful) * scale).min(Vec3::ONE);
    [row(Vec3::X, scale.x), row(Vec3::Y, scale.y), row(Vec3::Z, scale.z)]
}
