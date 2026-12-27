use ke_gpu::{
    ComputeDesc, Device, Filter, Format, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, Texture, TextureDesc,
    TextureUsage, ViewIndex, shader_data,
};
use ke_graph::{Extent, Frame, Pass, TextureId};
use ke_math::{Vec3, Vec4};

use super::air::{Air, AirTables};
use super::course::Course;
use super::moment::{Moment, Place, SkyLight, Source};
use crate::RenderError;
use crate::remaster::{Stage, ViewConstants};
use crate::shaders::sky::{DRAW_CS, VIEWS_CS};
use crate::water::{Store, Stored};

/// Draws the sky of the area that the player is in.
#[derive(Debug)]
pub(crate) struct Heaven {
    device: Device,
    store: Store,
    views: Pipeline,
    draw: Pipeline,
    ends: SamplerIndex,
    placed: Option<Placed>,
}

/// The sky of an area on the graphics card.
#[derive(Debug)]
struct Placed {
    place: Place,
    tables: Option<Stored>,
    /// How the sky looks in every direction, for each sun and moon.
    views: Texture,
    moment: Moment,
    /// The light on the far land, as a share of what the original painted.
    land: Vec3,
    /// The suns and moons for which `views` were made.
    seen: Option<[Source; Moment::SOURCES]>,
}

/// The sky in a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeavenFrame<'f> {
    air: Option<Air>,
    bends: f32,
    top: f32,
    tables: Option<TextureId<'f>>,
    views: TextureId<'f>,
    ends: SamplerIndex,
    pub(super) sources: [Source; Moment::SOURCES],
    pub(super) arriving: [Vec3; 2],
    light: SkyLight,
    pole: Vec3,
    turned: f32,
    stars: f32,
    sky: f32,
    land: Option<Vec4>,
    land_fade: f32,
}

shader_data! {
    /// `Air` in `air.hlsli`.
    struct AirConstants {
        gas: Vec3,
        gas_height: f32,
        dust: Vec3,
        dust_height: f32,
        dust_dark: Vec3,
        ozone_height: f32,
        ozone: Vec3,
        radius: f32,
        ground: Vec3,
        top: f32,
        forwards: f32,
        ring: f32,
        ring_forwards: f32,
        bends: f32,
        tables: ViewIndex,
        views: ViewIndex,
        ends: SamplerIndex,
        unused: u32,
    }

    /// `Heaven` in `heaven.hlsli`.
    struct HeavenConstants {
        air: AirConstants,
        ways: [Vec4; Moment::SOURCES],
        lights: [Vec4; Moment::SOURCES],
        pole: Vec3,
        turned: f32,
        stars: f32,
        has_discs: bool,
    }

    struct ViewsConstants {
        air: AirConstants,
        ways: [Vec4; Moment::SOURCES],
    }

    struct ViewsPush { target: ViewIndex, sources: u32 }

    struct DrawConstants {
        view: ViewConstants,
        heaven: HeavenConstants,
    }

    struct DrawPush { picture: ViewIndex, motion: ViewIndex, depth: ViewIndex }
}

/// Directions around a sun, and heights: `VIEW_SIZE` in `air.hlsli`.
const VIEW: Extent = Extent::new(64, 192);

impl Heaven {
    pub(crate) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |name, shader| device.create_compute_pipeline(&ComputeDesc { name, shader });
        Ok(Self {
            device: device.clone(),
            store: Store::new(device)?,
            views: pipeline("sky: views", &VIEWS_CS)?,
            draw: pipeline("sky: draw", &DRAW_CS)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
            placed: None,
        })
    }

    /// Takes the sky of another area, or none.
    pub(crate) fn enter(&mut self, place: Option<Place>) -> Result<(), RenderError> {
        self.placed = None;
        let Some(place) = place else { return Ok(()) };
        let tables = place
            .air
            .as_ref()
            .map(|air| self.store.picture("sky: air", Format::Rgba16Float, AirTables::SIZE, &air.picture()));
        let views = self.device.create_texture(&TextureDesc {
            name: "sky: views",
            format: Format::Rgba16Float,
            width: VIEW.width,
            height: VIEW.height,
            layers: 2 * Moment::SOURCES as u16,
            usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
            ..Default::default()
        })?;
        let moment = place.moment(place.hour());
        let land = place.land_light(&moment);
        self.placed = Some(Placed { tables: tables.transpose()?, views, moment, land, seen: None, place });
        Ok(())
    }

    /// Brings the sky to an hour, or to that of the area, and gets it ready for the passes of this frame. Nothing when the area
    /// has no sky of ours.
    pub(crate) fn begin<'f>(&mut self, frame: &mut Frame<'f>, hour: Option<f32>) -> Option<HeavenFrame<'f>> {
        let Placed { place, tables, views, moment, land, seen } = self.placed.as_mut()?;
        let hour = hour.unwrap_or(place.hour());
        if moment.hour != hour {
            *moment = place.moment(hour);
            *land = place.land_light(moment);
        }
        let air = place.air.as_ref().map(|tables| tables.air);
        let heaven = HeavenFrame {
            air,
            bends: place.bends(),
            top: air.map_or(0.0, |air| air.top()),
            tables: tables.as_mut().map(|tables| self.store.send(frame, "sky: air", tables)),
            views: frame.import_texture("sky: views", views),
            ends: self.ends,
            sources: moment.sources,
            arriving: moment.arriving,
            light: moment.light,
            pole: moment.pole,
            turned: Course::turned(hour),
            stars: moment.gain * STARS,
            sky: place.planet.sky,
            land: place.sky.land.map(|painted| land.extend(painted.top.to_radians().sin())),
            land_fade: place.sky.land.map_or(1.0, |land| land.fade.to_radians().sin()),
        };
        // The light of a source only makes the same picture brighter.
        let ways = |sources: &[Source; Moment::SOURCES]| sources.map(|source| source.way);
        if air.is_some() && seen.as_ref().is_none_or(|seen| ways(seen) != ways(&moment.sources)) {
            let mut pass = frame.pass("sky: views");
            let lit = (0..Moment::SOURCES).filter(|index| moment.sources[*index].light != Vec3::ZERO);
            let push = ViewsPush { target: pass.write(heaven.views), sources: lit.map(|index| 1 << index).sum() };
            let air = heaven.air(&mut pass, false);
            pass.constants(&ViewsConstants { air, ways: heaven.ways() });
            pass.dispatch(&self.views, &push, [VIEW.width / 8, VIEW.height / 8, Moment::SOURCES as u32]);
            *seen = Some(moment.sources);
        }
        Some(heaven)
    }

    /// Draws the sky wherever nothing solid is. The discs of the suns are for the player's picture alone: whoever takes other
    /// pictures adds the light of the suns by himself.
    pub(crate) fn draw<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        heaven: &HeavenFrame<'f>,
        has_discs: bool,
    ) {
        let mut pass = frame.pass("sky: draw");
        let push = DrawPush {
            picture: pass.modify(stage.targets.picture),
            motion: pass.modify(stage.targets.motion),
            depth: pass.read(stage.targets.depth),
        };
        let heaven = HeavenConstants {
            air: heaven.air(&mut pass, true),
            ways: heaven.ways(),
            lights: heaven.sources.map(|source| source.light.extend(heaven.sky)),
            pole: heaven.pole,
            turned: heaven.turned,
            stars: heaven.stars,
            has_discs,
        };
        pass.constants(&DrawConstants { view: stage.view.constants(), heaven });
        pass.dispatch(&self.draw, &push, stage.view.size().groups(8));
    }
}

/// How much brighter stars are than they really are, so that a display shows them.
const STARS: f32 = 6.0;

impl<'f> HeavenFrame<'f> {
    /// The light on the ground.
    pub(crate) fn light(&self) -> &SkyLight {
        &self.light
    }

    /// The light on the painted land, and the sine of the height up to which it is kept. Nothing when none of it is.
    pub(crate) fn land(&self) -> Option<(Vec4, f32)> {
        self.land.map(|land| (land, self.land_fade))
    }

    fn ways(&self) -> [Vec4; Moment::SOURCES] {
        self.sources.map(|source| source.way.extend(source.radius))
    }

    /// Lets the shaders of a pass know the air. `has_views` is for those that show it.
    fn air(&self, pass: &mut Pass<'_, 'f>, has_views: bool) -> AirConstants {
        let air = self.air.unwrap_or_default();
        AirConstants {
            gas: air.gas,
            gas_height: air.gas_height,
            dust: air.dust,
            dust_height: air.dust_height,
            dust_dark: air.dust_dark,
            ozone_height: air.ozone_height,
            ozone: air.ozone,
            radius: air.radius,
            ground: air.ground,
            top: self.top,
            forwards: air.forwards,
            ring: air.ring,
            ring_forwards: air.ring_forwards,
            bends: self.bends,
            tables: self.tables.map_or(ViewIndex::NONE, |tables| pass.read(tables)),
            views: if has_views && self.air.is_some() { pass.read(self.views) } else { ViewIndex::NONE },
            ends: self.ends,
            unused: 0,
        }
    }
}
