use ke_gpu::{ComputeDesc, Device, Pipeline, UploadSlice, ViewIndex, shader_data};
use ke_graph::{BufferId, Extent, Frame, Pass};
use ke_math::Vec3;

use super::light::to_light;
use super::probes::Probes;
use super::view::FrameView;
use crate::RenderError;
use crate::rows::{Row, rows};
use crate::scene::Lamp;
use crate::shaders::remaster::LAMPS_CS;

/// Finds out which lamps and probes reach which part of the space in front of a camera, so that a pixel only asks for those
/// near it.
#[derive(Debug)]
pub(crate) struct LampPass(Pipeline);

/// The lamps of one picture.
#[derive(Clone, Debug)]
pub(crate) struct Lamps<'f> {
    table: UploadSlice,
    count: u32,
    /// For every part of the space a bit for each lamp, then one for each probe.
    cells: BufferId<'f>,
}

rows! {
    /// `NearLamp` in `lamps.hlsli`.
    struct LampRow {
        position: Vec3,
        /// Nothing beyond that is lit by it.
        reach: f32,
        /// What a white matte surface gives back that faces it from near by.
        light: Vec3,
        /// Whether the lightmaps have its light already.
        is_baked: u32,
    }
}

shader_data! {
    /// `LampPlaces` in `lamps.hlsli`.
    pub(crate) struct LampConstants {
        table: ViewIndex,
        first: u32,
        count: u32,
        cells: ViewIndex,
    }

    struct Push {
        lamps: LampConstants,
        /// How many cells there are across and down.
        columns: Extent,
        /// The rows of the probes, and how many there are.
        probes: ViewIndex,
        probe_count: u32,
    }
}

/// The most lamps in a picture: `LAMP_WORDS` in `lamps.hlsli` has a bit for each.
const MOST: usize = 128;
/// The bytes of a cell there.
const CELL_BYTES: u64 = 24;
/// A cell is so many pixels wide and high, and there are so many of them one behind the other: as in `lamps.hlsli`.
const CELL_PIXELS: u32 = 64;
const CELL_SLICES: u32 = 24;

impl LampPass {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_compute_pipeline(&ComputeDesc { name: "lamps", shader: &LAMPS_CS })?))
    }

    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        view: &FrameView,
        lamps: &[Lamp],
        probes: Option<&Probes<'f>>,
    ) -> Result<Lamps<'f>, RenderError> {
        let rows = choose(lamps, view.eye());
        let mut bytes = vec![0; rows.len().max(1) * LampRow::SIZE];
        rows.iter().zip(bytes.as_chunks_mut::<{ LampRow::SIZE }>().0).for_each(|(row, bytes)| row.write(bytes));
        let columns = view.size().divided_by(CELL_PIXELS);
        let size = u64::from(columns.width * columns.height * CELL_SLICES) * CELL_BYTES;
        let lamps = Lamps {
            table: frame.upload(&bytes)?,
            count: rows.len() as u32,
            cells: frame.buffer("lamps in cells", size),
        };
        let mut pass = frame.pass("lamps");
        let cells = pass.write(lamps.cells);
        let (probes, probe_count) = probes.map_or((ViewIndex::NONE, 0), |probes| probes.read_rows_in(&mut pass));
        pass.constants(&view.constants());
        pass.dispatch(
            &self.0,
            &Push { lamps: LampConstants { cells, ..lamps.places() }, columns, probes, probe_count },
            [columns.width.div_ceil(4), columns.height.div_ceil(4), CELL_SLICES.div_ceil(4)],
        );
        Ok(lamps)
    }
}

impl<'f> Lamps<'f> {
    /// Lets the shaders of a pass find the lamps.
    pub(super) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> LampConstants {
        LampConstants { cells: pass.read(self.cells), ..self.places() }
    }

    fn places(&self) -> LampConstants {
        LampConstants {
            table: self.table.buffer().read_view(),
            first: self.table.offset() as u32,
            count: self.count,
            cells: ViewIndex::NONE,
        }
    }
}

/// The lamps that shine from a place. When there are too many, the ones whose light ends farthest from the eye stay out.
fn choose(lamps: &[Lamp], eye: Vec3) -> Vec<LampRow> {
    let local = lamps.iter().filter(|lamp| !lamp.is_ambient && lamp.radius > 0.0 && lamp.radius < Lamp::FAR);
    let mut rows: Vec<LampRow> = local
        .map(|lamp| LampRow {
            position: lamp.position,
            reach: lamp.radius,
            light: to_light(lamp.color),
            is_baked: lamp.is_baked.into(),
        })
        .filter(|row| row.light != Vec3::ZERO)
        .collect();
    let away = |row: &LampRow| row.position.distance(eye) - row.reach;
    rows.sort_by(|a, b| away(a).total_cmp(&away(b)));
    rows.truncate(MOST);
    rows
}
