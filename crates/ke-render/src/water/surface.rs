use ke_gpu::{
    BlendMode, ComputeDesc, DepthTest, Device, Filter, Format, MeshDesc, Outside, Pipeline, SamplerDesc, SamplerIndex,
    Sampling, Texture, TextureDesc, TextureUsage, ViewIndex, shader_data,
};
use ke_graph::{Contents, Frame, TextureId};
use ke_math::Vec4;

use super::content::Kind;
use super::frame::{CardBody, WaterAround, WaterFrame};
use super::grid::{Patch, patches};
use super::mirrors::Mirrored;
use super::waves::CascadeRow;
use crate::RenderError;
use crate::remaster::{Behind, FrameView, LightConstants, Stage, Targets, ViewConstants};
use crate::rows::Row;
use crate::shaders::water::{FOAM_CS, HALVE_CS, SURFACE_AS, SURFACE_MS, SURFACE_PS};

/// Draws the surfaces of all bodies of water in an area.
#[derive(Debug)]
pub(super) struct Surfaces {
    pipeline: Pipeline,
    make_foam: Pipeline,
    halve: Pipeline,
    foam: Texture,
    has_foam: bool,
    pub(super) repeats: SamplerIndex,
    pub(super) ends: SamplerIndex,
}

/// Pieces of the surfaces.
#[derive(Debug, Default)]
pub(super) struct InView {
    patches: Vec<Patch>,
    /// For each body in view its number, where its patches start in bytes, and how many they are.
    bodies: Vec<(usize, u32, u32)>,
}

impl InView {
    pub(super) fn is_empty(&self) -> bool {
        self.patches.is_empty()
    }
}

const FOAM_SIZE: u32 = 1024;
const FOAM_LEVELS: u16 = 7;

shader_data! {
    /// `WaterConstants` in water.hlsli.
    struct WaterConstants {
        view: ViewConstants,
        light: LightConstants,
        around: WaterAround,
        planes: [Vec4; 6],
        moves: ViewIndex,
        moves_before: ViewIndex,
        slopes: ViewIndex,
        foam: ViewIndex,
        behind: ViewIndex,
        behind_depth: ViewIndex,
        sky: ViewIndex,
        mirror: ViewIndex,
        mirror_depth: ViewIndex,
        mirror_body: u32,
        cascade_count: u32,
        repeats: SamplerIndex,
        ends: SamplerIndex,
        seconds_before: f32,
        touches: ViewIndex,
        first_touch: u32,
        touch_count: u32,
        rain: f32,
        cascade_0: CascadeRow,
        cascade_1: CascadeRow,
        cascade_2: CascadeRow,
        cascade_3: CascadeRow,
        lost_slopes: [Vec4; 7],
    }

    /// `Push` in surface.hlsli.
    struct Push { table: ViewIndex, patches: u32, body: u32, patch_count: u32 }

    struct MakeFoam { target: ViewIndex, size: u32 }

    struct Halve { sizes: [u32; 4], more_sizes: [u32; 3] }
}

impl Surfaces {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let compute = |shader| device.create_compute_pipeline(&ComputeDesc { name: "water: foam", shader });
        let sampler =
            |filter, outside| device.sampler(SamplerDesc { filter, outside: [outside; 2], sampling: Sampling::Value });
        Ok(Self {
            pipeline: device.create_mesh_pipeline(&MeshDesc {
                name: "water: surface",
                amplification: Some(&SURFACE_AS),
                mesh: &SURFACE_MS,
                pixel: Some(&SURFACE_PS),
                colors: &[Targets::PICTURE, Targets::MOTION, Targets::MASK],
                depth_format: Some(Targets::DEPTH),
                depth: DepthTest::Write,
                blend: BlendMode::Opaque,
                two_sided: false,
            })?,
            make_foam: compute(&FOAM_CS)?,
            halve: compute(&HALVE_CS)?,
            foam: device.create_texture(&TextureDesc {
                name: "water: foam",
                format: Format::Rgba8Unorm,
                width: FOAM_SIZE,
                height: FOAM_SIZE,
                layers: 2,
                mips: FOAM_LEVELS,
                usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
                ..Default::default()
            })?,
            has_foam: false,
            repeats: sampler(Filter::Anisotropic(8), Outside::Repeat)?,
            ends: sampler(Filter::Linear, Outside::Clamp)?,
        })
    }

    /// The pieces of all bodies that the camera sees.
    pub(super) fn in_view(view: &FrameView, bodies: &[CardBody]) -> InView {
        let planes = planes(view);
        let mut found = InView::default();
        for (number, body) in bodies.iter().enumerate() {
            let waves = if body.body.kind == Kind::Sea { 3.0 } else { 0.5 };
            let patches = patches(view.eye(), body.heights, waves, body.bounds, &planes);
            if !patches.is_empty() {
                found.bodies.push((number, (found.patches.len() * Patch::SIZE) as u32, patches.len() as u32));
                found.patches.extend(patches);
            }
        }
        found
    }

    /// Adds the passes that draw what is in view over the picture.
    pub(super) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        in_view: InView,
        water: &WaterFrame<'f>,
        behind: &Behind<'f>,
        mirrored: &Mirrored<'f>,
    ) -> Result<(), RenderError> {
        let table = frame.upload(&super::bytes(&in_view.patches))?;
        let foam = frame.import_texture("water: foam", &self.foam);
        if !self.has_foam {
            self.has_foam = true;
            let mut pass = frame.pass("water: make foam");
            let push = MakeFoam { target: pass.write(foam), size: FOAM_SIZE };
            pass.dispatch(&self.make_foam, &push, [FOAM_SIZE / 8, FOAM_SIZE / 8, 2]);
            let mut pass = frame.pass("water: smaller foam");
            let _ = pass.modify(foam);
            let [a, b, c, d, more_sizes @ ..] =
                std::array::from_fn::<u32, 7, _>(|mip| pass.mip(foam, mip as u16).raw());
            pass.dispatch(&self.halve, &Halve { sizes: [a, b, c, d], more_sizes }, [FOAM_SIZE / 64, FOAM_SIZE / 64, 2]);
        }

        let mut pass = frame.pass("water: surfaces");
        let around = water.read_in(&mut pass);
        let [cascade_0, cascade_1, cascade_2, cascade_3] = water.cascades;
        let light = stage.light.read_in(&mut pass);
        let mut read = |texture: Option<TextureId<'f>>| texture.map_or(ViewIndex::NONE, |texture| pass.read(texture));
        let constants = WaterConstants {
            view: stage.view.constants(),
            light,
            around,
            planes: planes(stage.view),
            moves: read(Some(water.waves.moves)),
            moves_before: read(Some(water.waves.moves_before)),
            slopes: read(Some(water.waves.slopes)),
            foam: read(Some(foam)),
            behind: read(Some(behind.picture)),
            behind_depth: read(Some(behind.depth)),
            sky: read(mirrored.sky),
            mirror: read(mirrored.calm.map(|(_, targets)| targets.picture)),
            mirror_depth: read(mirrored.calm.map(|(_, targets)| targets.depth)),
            mirror_body: mirrored.calm.map_or(u32::MAX, |(body, _)| body as u32),
            cascade_count: water.cascade_count,
            repeats: self.repeats,
            ends: self.ends,
            seconds_before: water.seconds[1],
            touches: water.touches.buffer().read_view(),
            first_touch: water.touches.offset() as u32,
            touch_count: water.touch_count,
            rain: water.rain,
            cascade_0,
            cascade_1,
            cascade_2,
            cascade_3,
            lost_slopes: water.lost_slopes,
        };
        pass.constants(&constants);
        pass.color(stage.targets.picture, Contents::Keep);
        pass.color(stage.targets.motion, Contents::Keep);
        pass.color(stage.targets.mask, Contents::Keep);
        pass.depth(stage.targets.depth, Contents::Keep);
        let pipeline = self.pipeline.clone();
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            let start = table.offset() as u32;
            for (body, patches, patch_count) in in_view.bodies {
                commands.push(&Push {
                    table: table.buffer().read_view(),
                    patches: start + patches,
                    body: body as u32,
                    patch_count,
                });
                commands.dispatch_mesh([patch_count.div_ceil(TASK_PATCHES), 1, 1]);
            }
        });
        Ok(())
    }
}

/// The sides of what the camera sees. A sea goes on beyond the far one, up to the horizon.
fn planes(view: &FrameView) -> [Vec4; 6] {
    let mut planes = view.planes();
    planes[5] = Vec4::W;
    planes
}

/// How many patches an amplification shader group looks at. The same in surface.hlsli.
const TASK_PATCHES: u32 = 32;

const _: () = assert!(size_of::<Patch>() == 12);
