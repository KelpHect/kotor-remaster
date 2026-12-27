use ke_frame::Camera;
use ke_gpu::{ComputeDesc, Device, Pipeline, SamplerIndex, Texture, TextureDesc, TextureUsage, ViewIndex, shader_data};
use ke_graph::{Extent, Frame, TextureId};
use ke_math::Vec3;

use super::Kind;
use super::frame::CardBody;
use crate::RenderError;
use crate::remaster::{FrameView, Targets};
use crate::shaders::water::BLUR_CS;

/// Holds the sky that the open sea mirrors, beyond the last probe, and says how calm water sees its surroundings.
#[derive(Debug)]
pub(super) struct Mirrors {
    blur: Pipeline,
    ends: SamplerIndex,
    /// The sky as a cube whose smaller sizes are blurred.
    sky: Texture,
    /// Whether the cube shows the sky of the area.
    is_done: bool,
}

/// What water mirrors in a frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mirrored<'f> {
    /// The cube of the sky, once it is made.
    pub(super) sky: Option<TextureId<'f>>,
    /// The number of a calm body, and what a mirror in the place of its surface shows.
    pub(super) calm: Option<(usize, Targets<'f>)>,
}

shader_data! {
    struct Push {
        target: ViewIndex,
        size: u32,
        blur: f32,
        ends: SamplerIndex,
        sides: [u32; 4],
        more_sides: [u32; 2],
    }
}

const SIZE: u32 = 256;
const LEVELS: u16 = 7;

/// Calm water farther away than this, in metres, mirrors the sky alone.
const NEAR: f32 = 60.0;

impl Mirrors {
    pub(super) fn new(device: &Device, ends: SamplerIndex) -> Result<Self, RenderError> {
        Ok(Self {
            blur: device.create_compute_pipeline(&ComputeDesc { name: "water: blur", shader: &BLUR_CS })?,
            ends,
            sky: device.create_texture(&TextureDesc {
                name: "water: sky",
                format: Targets::PICTURE,
                width: SIZE,
                height: SIZE,
                layers: 6,
                mips: LEVELS,
                cube: true,
                usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
                ..Default::default()
            })?,
            is_done: false,
        })
    }

    /// Forgets the sky, because the area is another one.
    pub(super) fn leave(&mut self) {
        self.is_done = false;
    }

    /// The views that the cube of the sky is made from, in the order of its sides, while it is missing.
    pub(super) fn sky_views(&self, eye: Vec3) -> Option<[FrameView; 6]> {
        if self.is_done {
            return None;
        }
        let sides = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
        Some(sides.map(|forward| {
            let up = if forward.z == 0.0 { Vec3::Z } else { Vec3::Y };
            let camera = Camera { eye, forward, up, field_of_view: 90.0, ..Camera::default() };
            FrameView::new(camera, Extent::new(SIZE, SIZE))
        }))
    }

    /// Makes the cube from the pictures of [`sky_views`](Self::sky_views).
    pub(super) fn finish_sky<'f>(&mut self, frame: &mut Frame<'f>, pictures: &[TextureId<'f>]) {
        self.is_done = true;
        let sky = frame.import_texture("water: sky", &self.sky);
        let mut pass = frame.pass("water: sky");
        let mut sides = [0; 6];
        for (side, picture) in sides.iter_mut().zip(pictures) {
            *side = pass.read(*picture).raw();
        }
        let _ = pass.write(sky);
        let targets: Vec<ViewIndex> = (0..LEVELS).map(|level| pass.mip(sky, level)).collect();
        let [a, b, c, d, e, f] = sides;
        let (blur, ends) = (self.blur.clone(), self.ends);
        pass.record(move |commands| {
            commands.pipeline(&blur);
            for (level, target) in targets.into_iter().enumerate() {
                let size = SIZE >> level;
                let blur = if level == 0 { 0.0 } else { 0.012 * 2.1_f32.powi(level as i32) };
                commands.push(&Push { target, size, blur, ends, sides: [a, b, c, d], more_sides: [e, f] });
                commands.dispatch([size.div_ceil(8), size.div_ceil(8), 6]);
            }
        });
    }

    pub(super) fn sky<'f>(&self, frame: &mut Frame<'f>) -> Option<TextureId<'f>> {
        self.is_done.then(|| frame.import_texture("water: sky", &self.sky))
    }
}

/// The number of the calm body that is nearest to the eye, if one is near.
pub(super) fn calm_near(bodies: &[CardBody], eye: Vec3) -> Option<usize> {
    // A mirror is flat, and what comes down a hill isn't.
    let is_flat = |body: &CardBody| body.heights[1] - body.heights[0] < 0.3;
    let is_calm = |body: &CardBody| {
        !matches!(body.body.kind, Kind::Sea | Kind::Puddle) && is_flat(body) && eye.z > body.body.level
    };
    let away = |body: &CardBody| body.nearest_to(eye).distance(eye);
    let near = bodies.iter().enumerate().filter(|(_, body)| is_calm(body) && away(body) < NEAR);
    near.min_by(|a, b| away(a.1).total_cmp(&away(b.1))).map(|(number, _)| number)
}
