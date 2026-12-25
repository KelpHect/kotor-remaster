use ke_assets::Layers;
use ke_formats::ResRef;
use ke_frame::Camera;
use ke_gpu::{
    Buffer, BufferDesc, ComputeDesc, Device, Filter, Format, MemoryKind, Outside, Pipeline, SamplerDesc, SamplerIndex,
    Sampling, Shader, Texture, TextureDesc, TextureUsage, ViewIndex, shader_data,
};
use ke_graph::{BufferId, Extent, Frame, Pass, Shape, TextureId};
use ke_math::Vec3;

use super::places::{ProbePlace, find_places};
use super::targets::Targets;
use super::view::FrameView;
use crate::RenderError;
use crate::shaders::remaster::{PROBE_FILTER_CS, PROBE_ROW_CS, PROBE_SIDES_CS, PROBE_SMALLER_CS};

/// Takes pictures of the surroundings from places all over an area, one place in a frame.
#[derive(Debug)]
pub(crate) struct ProbePass {
    device: Device,
    sides: Pipeline,
    smaller: Pipeline,
    filter: Pipeline,
    row: Pipeline,
    ends: SamplerIndex,
    area: ResRef,
    set: Option<ProbeSet>,
}

/// The probes of an area.
#[derive(Debug)]
struct ProbeSet {
    places: Vec<ProbePlace>,
    cubes: Texture,
    rows: Buffer,
    /// How many have their picture, from the first on.
    done: usize,
}

/// The finished probes in a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Probes<'f> {
    cubes: TextureId<'f>,
    rows: BufferId<'f>,
    count: u32,
    ends: SamplerIndex,
}

shader_data! {
    /// `ProbePlaces` in `probes.hlsli`.
    pub(crate) struct ProbeConstants {
        cubes: ViewIndex,
        rows: ViewIndex,
        count: u32,
        ends: SamplerIndex,
    }

    struct SidesPush {
        cube: ViewIndex,
        pictures: [u32; 3],
        more_pictures: [u32; 3],
        unused: u32,
        depths: [u32; 3],
        more_depths: [u32; 3],
    }

    struct SmallerPush {
        from: ViewIndex,
        to: ViewIndex,
        size: u32,
    }

    struct FilterPush {
        cube: ViewIndex,
        target: ViewIndex,
        size: u32,
        first_layer: u32,
        ends: SamplerIndex,
        roughness: f32,
    }

    struct RowPush {
        cube: ViewIndex,
        rows: ViewIndex,
        number: u32,
        ends: SamplerIndex,
        position: Vec3,
        reach: f32,
    }
}

/// The side of a cube in pixels, and its sizes: as in `probes.hlsli`.
const SIZE: u32 = 128;
const LEVELS: u16 = 6;
/// The bytes of a `Probe` there.
const ROW_BYTES: u64 = 192;

impl ProbePass {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |name, shader: &'static Shader| device.create_compute_pipeline(&ComputeDesc { name, shader });
        Ok(Self {
            device: device.clone(),
            sides: pipeline("probe: sides", &PROBE_SIDES_CS)?,
            smaller: pipeline("probe: smaller", &PROBE_SMALLER_CS)?,
            filter: pipeline("probe: filter", &PROBE_FILTER_CS)?,
            row: pipeline("probe: row", &PROBE_ROW_CS)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
            area: ResRef::default(),
            set: None,
        })
    }

    /// Goes to an area, if it is another one, and finds places for its probes.
    pub(super) fn enter(&mut self, area: ResRef, layers: &Layers) -> Result<(), RenderError> {
        if self.area == area {
            return Ok(());
        }
        (self.area, self.set) = (area, None);
        let places = find_places(layers, area);
        if places.is_empty() {
            return Ok(());
        }
        let cubes = self.device.create_texture(&TextureDesc {
            name: "probes",
            format: Format::Rg11B10Float,
            width: SIZE,
            height: SIZE,
            layers: 6 * places.len() as u16,
            mips: LEVELS,
            cube: true,
            usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
            ..Default::default()
        })?;
        let rows = self.device.create_buffer(&BufferDesc {
            name: "probe rows",
            size: places.len() as u64 * ROW_BYTES,
            memory: MemoryKind::Gpu,
            shader_writes: true,
        })?;
        self.set = Some(ProbeSet { places, cubes, rows, done: 0 });
        Ok(())
    }

    /// Whether every place has its picture.
    pub(super) fn is_complete(&self) -> bool {
        self.set.as_ref().is_none_or(|set| set.done == set.places.len())
    }

    /// The views of the next place that needs a picture, in the order of the sides of a cube.
    pub(super) fn next_views(&self) -> Option<[FrameView; 6]> {
        let set = self.set.as_ref()?;
        let eye = set.places.get(set.done)?.position;
        let sides = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
        Some(sides.map(|forward| {
            let up = if forward.z == 0.0 { Vec3::Z } else { Vec3::Y };
            let camera = Camera { eye, forward, up, field_of_view: 90.0, ..Camera::default() };
            FrameView::new(camera, Extent::new(SIZE, SIZE))
        }))
    }

    /// Makes a probe from the pictures of [`next_views`](Self::next_views).
    pub(super) fn finish<'f>(&mut self, frame: &mut Frame<'f>, view: &FrameView, sides: &[Targets<'f>; 6]) {
        let Some(set) = &mut self.set else { return };
        let (number, place) = (set.done as u32, set.places[set.done]);
        let size = Extent::new(SIZE, SIZE);
        let cube =
            frame.texture("surroundings", Format::Rgba16Float, Shape { size, mips: LEVELS, layers: 6, cube: true });
        let mut pass = frame.pass("probe: sides");
        let [a, b, c, d, e, f] = sides.map(|side| pass.read(side.picture).raw());
        let [g, h, i, j, k, l] = sides.map(|side| pass.read(side.depth).raw());
        let push = SidesPush {
            cube: pass.write(cube),
            pictures: [a, b, c],
            more_pictures: [d, e, f],
            unused: 0,
            depths: [g, h, i],
            more_depths: [j, k, l],
        };
        pass.constants(&view.constants());
        pass.dispatch(&self.sides, &push, [SIZE / 8, SIZE / 8, 6]);

        for level in 1..LEVELS {
            let mut pass = frame.pass("probe: smaller");
            let _ = pass.modify(cube);
            let size = SIZE >> level;
            let push = SmallerPush { from: pass.mip(cube, level - 1), to: pass.mip(cube, level), size };
            pass.dispatch(&self.smaller, &push, [size.div_ceil(8), size.div_ceil(8), 6]);
        }

        let cubes = frame.import_texture("probes", &set.cubes);
        let mut pass = frame.pass("probe: filter");
        let source = pass.read(cube);
        // Before the first there is nothing in it to keep.
        let _ = if number == 0 { pass.write(cubes) } else { pass.modify(cubes) };
        let levels: Vec<ViewIndex> = (0..LEVELS).map(|level| pass.mip(cubes, level)).collect();
        let (pipeline, ends) = (self.filter.clone(), self.ends);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            for (level, target) in levels.into_iter().enumerate() {
                let size = SIZE >> level;
                let roughness = level as f32 / f32::from(LEVELS - 1);
                commands.push(&FilterPush { cube: source, target, size, first_layer: number * 6, ends, roughness });
                commands.dispatch([size.div_ceil(8), size.div_ceil(8), 6]);
            }
        });

        let rows = frame.import_buffer("probe rows", &set.rows);
        let mut pass = frame.pass("probe: row");
        let push = RowPush {
            cube: pass.read(cube),
            rows: if number == 0 { pass.write(rows) } else { pass.modify(rows) },
            number,
            ends,
            position: place.position,
            reach: place.reach,
        };
        pass.dispatch(&self.row, &push, [1, 1, 1]);
        set.done += 1;
    }

    /// The probes that have a picture. None when there are none.
    pub(super) fn finished<'f>(&self, frame: &mut Frame<'f>) -> Option<Probes<'f>> {
        let set = self.set.as_ref().filter(|set| set.done > 0)?;
        Some(Probes {
            cubes: frame.import_texture("probes", &set.cubes),
            rows: frame.import_buffer("probe rows", &set.rows),
            count: set.done as u32,
            ends: self.ends,
        })
    }
}

impl ProbeConstants {
    /// There are no probes.
    pub(super) fn none(ends: SamplerIndex) -> Self {
        Self { cubes: ViewIndex::NONE, rows: ViewIndex::NONE, count: 0, ends }
    }
}

impl<'f> Probes<'f> {
    /// Lets the shaders of a pass use the probes.
    pub(super) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> ProbeConstants {
        ProbeConstants { cubes: pass.read(self.cubes), rows: pass.read(self.rows), count: self.count, ends: self.ends }
    }

    /// Lets the shaders of a pass find out where the probes are.
    pub(super) fn read_rows_in(&self, pass: &mut Pass<'_, 'f>) -> (ViewIndex, u32) {
        (pass.read(self.rows), self.count)
    }
}
