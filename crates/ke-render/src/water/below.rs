use ke_gpu::{BlendMode, ComputeDesc, DepthTest, Device, MeshDesc, Pipeline, SamplerIndex, ViewIndex, shader_data};
use ke_graph::{Contents, Frame};
use ke_math::Vec3;

use super::content::Liquid;
use super::waves::CascadeRow;
use super::{WaterAround, WaterFrame};
use crate::RenderError;
use crate::remaster::{Stage, Targets, ViewConstants};
use crate::shaders::water::{BELOW_CS, MOTES_MS, MOTES_PS};

/// Draws the water between the eye and everything else, when the eye is under water.
#[derive(Debug)]
pub(super) struct BelowPass {
    haze: Pipeline,
    motes: Pipeline,
}

/// The water that the eye is in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Depths {
    /// How high the surface stands.
    pub(super) level: f32,
    pub(super) liquid: Liquid,
    /// What one sees where nothing else is, looking level.
    pub(super) far: Vec3,
    /// The light that comes in through the surface.
    pub(super) above: Vec3,
    pub(super) drift: Vec3,
    /// How strong shafts of light are.
    pub(super) shafts: f32,
}

shader_data! {
    /// `Below` in below.cs.hlsl.
    struct Haze {
        view: ViewConstants,
        around: WaterAround,
        lost: Vec3,
        level: f32,
        far: Vec3,
        seconds: f32,
        above: Vec3,
        shafts: f32,
        sun_way: Vec3,
        slopes: ViewIndex,
        cascade: CascadeRow,
        square: u32,
        repeats: SamplerIndex,
    }

    /// `Motes` in motes.ms.hlsl.
    struct Motes { view: ViewConstants, drift: Vec3, seconds: f32, light: Vec3, level: f32 }

    struct Push { picture: ViewIndex, depth: ViewIndex }
}

/// How many mesh shader groups of 32 motes there are.
const MOTES: u32 = 64;

impl BelowPass {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self {
            haze: device.create_compute_pipeline(&ComputeDesc { name: "water: below", shader: &BELOW_CS })?,
            motes: device.create_mesh_pipeline(&MeshDesc {
                name: "water: motes",
                amplification: None,
                mesh: &MOTES_MS,
                pixel: Some(&MOTES_PS),
                colors: &[Targets::PICTURE],
                depth_format: Some(Targets::DEPTH),
                depth: DepthTest::ReadOnly,
                blend: BlendMode::Premultiplied,
                two_sided: true,
            })?,
        })
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        water: &WaterFrame<'f>,
        depths: &Depths,
    ) {
        // The surface above is far away, so its finest waves can't be seen.
        let square = water.cascade_count - 2;
        let targets = stage.targets;
        let size = frame.size_of(targets.picture);
        let mut pass = frame.pass("water: below");
        let push = Push { picture: pass.modify(targets.picture), depth: pass.read(targets.depth) };
        let haze = Haze {
            view: stage.view.constants(),
            around: water.read_in(&mut pass),
            lost: depths.liquid.absorption + depths.liquid.scattering,
            level: depths.level,
            far: depths.far,
            seconds: water.seconds[0],
            above: depths.above,
            shafts: depths.shafts,
            sun_way: stage.light.sun_way(),
            slopes: pass.read(water.waves.slopes),
            cascade: water.cascades[square as usize],
            square,
            repeats: water.repeats,
        };
        pass.constants(&haze);
        pass.dispatch(&self.haze, &push, size.groups(8));

        let mut pass = frame.pass("water: motes");
        let light = depths.far * 14.0;
        let motes = Motes {
            view: stage.view.constants(),
            drift: depths.drift,
            seconds: water.seconds[0],
            light,
            level: depths.level,
        };
        pass.constants(&motes);
        pass.color(targets.picture, Contents::Keep);
        pass.test_depth(targets.depth);
        let pipeline = self.motes.clone();
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.dispatch_mesh([MOTES, 1, 1]);
        });
    }
}
