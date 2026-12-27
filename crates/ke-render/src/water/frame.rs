use ke_gpu::{Format, SamplerIndex, UploadSlice, ViewIndex, shader_data};
use ke_graph::{Pass, TextureId};
use ke_math::{Vec2, Vec3, Vec4};

use super::content::{Body, Kind, Liquid};
use super::ground::Ground;
use super::spectrum::Cascade;
use super::store::{Store, Stored};
use super::waves::{CascadeRow, WavePictures};
use crate::RenderError;
use crate::rows::rows;

/// A body of water on the graphics card.
#[derive(Debug)]
pub(super) struct CardBody {
    pub(super) body: Body,
    pub(super) liquid: Liquid,
    pub(super) ground: Stored,
    ground_origin: Vec2,
    ground_size: Vec2,
    /// Where it is drawn: the smallest X and Y, and the largest.
    pub(super) bounds: Vec4,
    /// How high its lowest and its highest place stand.
    pub(super) heights: [f32; 2],
    /// Nothing further below its surface than this lies in it.
    deepest: f32,
    /// Whether the fog of the area lies over it.
    has_fog: bool,
    /// How high streams stand, for every few metres, row by row. Empty for water that is level.
    levels: Vec<f32>,
}

/// The water of one frame, for the passes that draw it and for those that draw everything else.
#[derive(Clone, Debug)]
pub(crate) struct WaterFrame<'f> {
    pub(super) waves: WavePictures<'f>,
    /// The squares of waves, how many of them there are, and what each of their smaller sizes no longer shows.
    pub(super) cascades: [CascadeRow; 4],
    pub(super) cascade_count: u32,
    pub(super) lost_slopes: [Vec4; Cascade::LEVELS],
    pub(super) caustics: TextureId<'f>,
    pub(super) grounds: Vec<TextureId<'f>>,
    /// The rows of the bodies.
    pub(super) bodies: UploadSlice,
    /// The two squares of waves that the caustics come from.
    pub(super) squares: [Vec4; 2],
    pub(super) repeats: SamplerIndex,
    /// Where somebody has stepped into the water.
    pub(super) touches: UploadSlice,
    pub(super) touch_count: u32,
    /// How thick rain falls, from 0 to 1.
    pub(super) rain: f32,
    /// How high the surface stands under which the whole area lies. As low as can be when there is none.
    pub(super) ocean: f32,
    pub(super) seconds: [f32; 2],
}

shader_data! {
    /// `WaterAround` in `water/light.hlsli`: what a pass has in its constants to ask what water does to a place.
    pub(crate) struct WaterAround {
        table: ViewIndex,
        bodies: u32,
        count: u32,
        seconds: f32,
        caustics: ViewIndex,
        repeats: u32,
        /// How high the surface stands under which the whole area lies.
        ocean: f32,
        unused: u32,
        square_0: Vec4,
        square_1: Vec4,
    }
}

rows! {
    /// `Body` in body.hlsli.
    pub(super) struct BodyRow {
        bounds: Vec4,
        absorption: Vec3,
        level: f32,
        scattering: Vec3,
        forwards: f32,
        foam: Vec3,
        depth: f32,
        glow: Vec3,
        roughness: f32,
        bed: Vec3,
        falls: f32,
        ground: ViewIndex,
        ends: SamplerIndex,
        ground_origin: Vec2,
        ground_size: Vec2,
        surf: f32,
        run_up: f32,
        share: Vec4,
        caustic_share: Vec2,
        wet: f32,
        flow_speed: f32,
        room_light: Vec3,
        is_open: f32,
        heights: Vec2,
        has_fog: f32,
        deepest: f32,
    }
}

/// For how many places along each side the processor knows the level of a stream.
const LEVELS: usize = 64;

/// How rough the ripples make the surface that are shorter than the shortest wave of the spectrum.
const ROUGHNESS: f32 = 0.035;

impl CardBody {
    pub(super) fn new(
        store: &Store,
        body: &Body,
        liquid: Liquid,
        ground: &Ground,
        has_fog: bool,
    ) -> Result<Self, RenderError> {
        let first = ground.cells.iter().map(|cell| [cell.depth, cell.shore, cell.edge, cell.level - body.level]);
        let second = ground.cells.iter().map(|cell| [cell.flow.x, cell.flow.y, cell.modelled, cell.stir]);
        let numbers: Vec<[f32; 4]> = first.chain(second).collect();
        let (low, high) = (ground.origin, ground.end());
        let far = 1e9;
        let bounds = match body.kind {
            Kind::Sea => Vec4::new(-far, -far, far, far),
            _ => Vec4::new(low.x, low.y, high.x, high.y),
        };
        let shown = ground.cells.iter().filter(|cell| cell.edge > 0.0);
        let heights = shown.fold([body.level; 2], |[low, high], cell| [low.min(cell.level), high.max(cell.level)]);
        // Where nobody has modelled its floor, or in a sea, it goes down without an end.
        let shown = ground.cells.iter().filter(|cell| cell.edge > 0.0);
        let depths = shown.map(|cell| if cell.modelled > 0.0 { cell.depth } else { far });
        let deepest = if body.kind == Kind::Sea { far } else { depths.fold(0.0, f32::max) + 0.05 };
        let count = if matches!(body.kind, Kind::Stream { .. }) { LEVELS * LEVELS } else { 0 };
        let levels = (0..count).map(|index| {
            let share = Vec2::new((index % LEVELS) as f32 + 0.5, (index / LEVELS) as f32 + 0.5) / LEVELS as f32;
            ground.at(low + (high - low) * share).level
        });
        Ok(Self {
            heights,
            deepest,
            has_fog,
            levels: levels.collect(),
            body: body.clone(),
            liquid,
            ground: store.picture("water: ground", Format::Rgba16Float, ground.size, &numbers)?,
            ground_origin: low,
            ground_size: high - low,
            bounds,
        })
    }

    /// The place on it that is nearest to a point.
    pub(super) fn nearest_to(&self, point: Vec3) -> Vec3 {
        let bounds = self.bounds;
        point.truncate().clamp(Vec2::new(bounds.x, bounds.y), Vec2::new(bounds.z, bounds.w)).extend(self.body.level)
    }

    /// How high it stands at a place.
    pub(super) fn level_at(&self, place: Vec2) -> f32 {
        let share = (place - self.ground_origin) / self.ground_size * LEVELS as f32;
        let [x, y] = share.to_array().map(|along| along.clamp(0.0, LEVELS as f32 - 1.0) as usize);
        self.levels.get(y * LEVELS + x).copied().unwrap_or(self.body.level)
    }

    /// How much of the waves of each square reaches it.
    fn share(&self, cascades: usize) -> [f32; 4] {
        let exposure = self.body.exposure;
        // Wind needs way over water to raise long waves, and small waters have none.
        let of_sea = match self.body.kind {
            Kind::Sea => [1.0; 4],
            Kind::Puddle => [0.0; 4],
            _ => [0.0, 0.0, 0.35, 1.0],
        };
        let of_pond = [0.6, 1.0, 0.0, 0.0];
        let shares = if cascades > 2 { of_sea } else { of_pond };
        let strength = match self.body.kind {
            Kind::Sea => 1.0,
            // What flows is never smooth.
            Kind::Stream { speed } => exposure.sqrt().max((0.25 + speed * 0.6).min(1.0)),
            _ => exposure.sqrt(),
        };
        shares.map(|share| share * strength)
    }

    pub(super) fn row(&self, cascades: usize, ends: SamplerIndex) -> BodyRow {
        let Body { level, depth, kind, shore, bed, room_light, .. } = self.body;
        let share = self.share(cascades);
        BodyRow {
            bounds: self.bounds,
            absorption: self.liquid.absorption,
            level,
            scattering: self.liquid.scattering,
            forwards: self.liquid.forwards,
            foam: self.liquid.foam,
            depth,
            glow: self.liquid.glow,
            roughness: ROUGHNESS,
            bed,
            falls: shore.slope,
            ground: self.ground.texture.sampled_view().unwrap_or(ViewIndex::NONE),
            ends,
            ground_origin: self.ground_origin,
            ground_size: self.ground_size,
            surf: shore.surf,
            run_up: shore.run_up,
            share: Vec4::from_array(share),
            caustic_share: Vec2::new(share[cascades - 2], share[cascades - 1]),
            wet: shore.wet.max(shore.run_up),
            flow_speed: if let Kind::Stream { speed } = kind { speed } else { 0.0 },
            room_light: room_light.unwrap_or(Vec3::ZERO),
            is_open: if room_light.is_none() { 1.0 } else { 0.0 },
            heights: Vec2::from_array(self.heights),
            has_fog: if self.has_fog { 1.0 } else { 0.0 },
            deepest: self.deepest,
        }
    }
}

impl<'f> WaterFrame<'f> {
    /// Lets a pass ask what the water does to a place, with the functions in `water/light.hlsli`. The result belongs into
    /// its constants.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> WaterAround {
        for ground in &self.grounds {
            pass.read(*ground);
        }
        let [square_0, square_1] = self.squares;
        WaterAround {
            table: self.bodies.buffer().read_view(),
            bodies: self.bodies.offset() as u32,
            count: self.grounds.len() as u32,
            seconds: self.seconds[0],
            caustics: pass.read(self.caustics),
            repeats: self.repeats.raw(),
            ocean: self.ocean,
            unused: 0,
            square_0,
            square_1,
        }
    }
}

impl Default for WaterAround {
    /// No water anywhere.
    fn default() -> Self {
        Self {
            table: ViewIndex::NONE,
            bodies: 0,
            count: 0,
            seconds: 0.0,
            caustics: ViewIndex::NONE,
            repeats: 0,
            ocean: f32::MIN,
            unused: 0,
            square_0: Vec4::ZERO,
            square_1: Vec4::ZERO,
        }
    }
}
