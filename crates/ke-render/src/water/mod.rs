//! The water of both games: seas, lakes, pools, streams and falls.
//!
//! [`survey`] finds the water of an area in the files of the game. Its result, [`AreaWater`], is content that people and
//! agents can refine in `content/water/<area>.json`. The Remaster draws it: `waves` makes the waves of the moment, `caustics`
//! the light that they gather, `wet` the wet ground, `mirrors` what the water
//! mirrors, `surface` the surfaces, `falls` what falls and `below` the view under water. `light.hlsli` tells the passes that
//! draw everything else what water does to a place.

mod below;
mod caustics;
mod content;
mod desk;
mod falls;
mod frame;
mod grid;
mod ground;
mod mirrors;
mod scenery;
mod spectrum;
pub(crate) mod store;
mod surface;
mod survey;
#[cfg(test)]
mod testing;
mod touches;
mod waves;
mod wet;

use std::sync::Arc;

use ke_assets::Layers;
use ke_formats::ResRef;
use ke_frame::AreaSettings;
use ke_gpu::Device;
use ke_graph::{Frame, TextureId};
use ke_math::{Vec3, Vec4};
use ke_reflect::Reflect;
use ke_reflect::json;

use crate::remaster::{Behind, FrameView, Light, Stage, Targets, to_light};
use crate::rows::Row;
use crate::scene::MeshKey;
use crate::{RenderError, Shot};
use below::BelowPass;
use caustics::Caustics;
use falls::{CardFall, Falls};
use frame::{BodyRow, CardBody};
use mirrors::{Mirrored, Mirrors, calm_near};
use spectrum::Spectrum;
pub(crate) use store::{Store, Stored};
use surface::Surfaces;
use touches::{Touch, Touches};
use waves::Waves;
use wet::WetGround;

pub(crate) use below::Depths;
pub use content::{AreaWater, Below, Body, Fall, Kind, Liquid, Liquids, Shore, Swell, Wind};
pub use desk::WaterDesk;
pub(crate) use frame::{WaterAround, WaterFrame};
pub use ground::{Cell, Ground};
pub use ke_scene::MeshName;
pub use scenery::{GroundFace, Part, Place, Scenery, SceneryError};
pub use survey::survey;

/// Draws the water of the area that the player is in.
#[derive(Debug)]
pub(crate) struct Water {
    device: Device,
    store: Store,
    waves: Waves,
    caustics: Caustics,
    wet_ground: WetGround,
    mirrors: Mirrors,
    surfaces: Surfaces,
    falls: Falls,
    below: BelowPass,
    source: Option<Source>,
    bodies: Vec<CardBody>,
    sheets: Vec<CardFall>,
    /// The sea that the whole area lies under, and what it consists of.
    ocean: Option<(Below, Liquid)>,
    /// What the original shows in place of what is drawn here.
    replaced: Vec<MeshKey>,
    touches: Touches,
    /// The clock in the last frame.
    seconds: Option<f64>,
}

/// What the water of an area was made of.
#[derive(Debug)]
struct Source {
    area: ResRef,
    layers: Arc<Layers>,
    /// The texts of our own files: that of the liquids and that of the area.
    texts: [Option<String>; 2],
}

/// The file with all liquids, by its place in our content.
const LIQUIDS: &str = "water/liquids.json";

/// The file of an area.
fn file_of(area: ResRef) -> String {
    format!("water/{area}.json")
}

/// What a file of ours says, unless it is missing or damaged.
fn read<T: Reflect>(place: &str, text: Option<&String>) -> Option<T> {
    json::from_document(text?).inspect_err(|error| ke_log::error!("{place}: {error}")).ok()
}

impl Water {
    pub(crate) fn new(device: &Device) -> Result<Self, RenderError> {
        let surfaces = Surfaces::new(device)?;
        Ok(Self {
            store: Store::new(device)?,
            waves: Waves::new(device)?,
            caustics: Caustics::new(device)?,
            wet_ground: WetGround::new(device)?,
            mirrors: Mirrors::new(device, surfaces.ends)?,
            surfaces,
            falls: Falls::new(device)?,
            below: BelowPass::new(device)?,
            device: device.clone(),
            source: None,
            bodies: Vec::new(),
            sheets: Vec::new(),
            ocean: None,
            replaced: Vec::new(),
            touches: Touches::default(),
            seconds: None,
        })
    }

    /// Takes the water of an area from its content file, or else finds it in the files of the game. Costs nothing while the
    /// area and its files are the same as in the last frame. The models of the area are read when somebody enters it.
    pub(crate) fn enter(&mut self, layers: &Arc<Layers>, area: ResRef) -> Result<(), RenderError> {
        if self.source.as_ref().is_some_and(|source| source.area == area && Arc::ptr_eq(&source.layers, layers)) {
            return Ok(());
        }
        let file = file_of(area);
        let texts = [LIQUIDS, &file].map(|place| layers.text(place));
        // Most of what changes in the layers has nothing to do with water.
        if let Some(source) = self.source.as_mut().filter(|source| source.area == area && source.texts == texts) {
            source.layers = layers.clone();
            return Ok(());
        }
        let liquids = read(LIQUIDS, texts[0].as_ref()).unwrap_or_else(Liquids::shipped);
        let refined = read(&file, texts[1].as_ref());
        self.source = Some(Source { area, layers: layers.clone(), texts });
        self.bodies.clear();
        self.sheets.clear();
        self.ocean = None;
        self.replaced.clear();
        self.touches.leave();
        self.mirrors.leave();
        self.seconds = None;
        let scenery = match Scenery::read(layers, area) {
            Ok(scenery) => scenery,
            Err(error) => {
                ke_log::warn!("no water in {area}: {error}");
                return Ok(());
            }
        };
        let water: AreaWater = refined.unwrap_or_else(|| survey(&scenery));

        let sea = water.bodies.iter().find(|body| body.kind == Kind::Sea);
        let spectrum = Spectrum {
            wind: water.wind,
            swell: water.swell.filter(|_| sea.is_some()),
            depth: sea.map_or(2.0, |sea| sea.depth),
        };
        self.waves.set(&self.store, spectrum, sea.is_some() || water.below.is_some())?;
        let liquid = |of: &str, name: &str| {
            liquids.find(name).copied().unwrap_or_else(|| {
                ke_log::error!("{area}, {of}: there is no liquid `{name}`");
                Liquid::default()
            })
        };
        for body in &water.bodies {
            let liquid = liquid(&body.name, &body.liquid);
            let ground = Ground::new(&scenery, &water, body);
            // The original draws a sea with the sky, where no fog lies over it.
            let has_fog = !scenery.parts_of(&body.meshes).all(|part| part.place == Place::Sky);
            self.bodies.push(CardBody::new(&self.store, body, liquid, &ground, has_fog)?);
        }
        for fall in &water.falls {
            let liquid = liquid(&fall.name, &fall.liquid);
            let Some(mut sheet) = CardFall::new(&self.device, &scenery, &water, fall, &liquid)? else { continue };
            // It falls in the room of the water that it falls into.
            let near = |body: &&CardBody| body.nearest_to(sheet.middle).distance(sheet.middle);
            let inland = self.bodies.iter().filter(|body| body.body.kind != Kind::Sea);
            let into = inland.min_by(|a, b| near(a).total_cmp(&near(b)));
            sheet.room_light = into.and_then(|body| body.body.room_light);
            self.sheets.push(sheet);
        }
        self.ocean = water.below.as_ref().map(|below| (below.clone(), liquid("below", &below.liquid)));
        let falls = water.falls.iter().flat_map(|fall| &fall.meshes);
        let replaced = water.bodies.iter().flat_map(|body| &body.meshes).chain(&water.painted).chain(falls);
        self.replaced.extend(replaced.map(|name| MeshKey::new(name.model, &name.node)));
        Ok(())
    }

    /// The meshes that the original shows in place of water that is drawn here.
    pub(crate) fn replaced(&self) -> &[MeshKey] {
        &self.replaced
    }

    /// Adds the passes that make the waves of the moment that a shot shows, and the light that they gather. `None` where the
    /// area has no water.
    pub(crate) fn begin<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        shot: &Shot<'_>,
    ) -> Result<Option<WaterFrame<'f>>, RenderError> {
        let Self { store, waves, caustics, surfaces, bodies, .. } = self;
        if bodies.is_empty() && self.ocean.is_none() {
            return Ok(None);
        }
        let seconds = f64::from(shot.seconds);
        let Some(pictures) = waves.add(frame, store, seconds) else { return Ok(None) };
        self.touches.update(shot, bodies);
        let touches = self.touches.all();
        let count = waves.lost_slopes().len();
        let squares = [count - 2, count - 1];
        let caustics = caustics.add(frame, &pictures, squares.map(|square| square as u32), surfaces.repeats);
        let rows: Vec<_> = bodies.iter().map(|body| body.row(count, surfaces.ends)).collect();
        // The card reads no empty buffers.
        let rows = if rows.is_empty() { vec![0; BodyRow::SIZE] } else { bytes(&rows) };
        let before = self.seconds.replace(seconds).unwrap_or(seconds);
        let cascades = waves.cascades();
        let lost = waves.lost_slopes();
        let lost_at = |level: usize| [0, 1, 2, 3].map(|square| lost.get(square).map_or(0.0, |lost| lost[level]));
        Ok(Some(WaterFrame {
            waves: pictures,
            cascades,
            cascade_count: count as u32,
            lost_slopes: std::array::from_fn(|level| Vec4::from_array(lost_at(level))),
            caustics,
            grounds: bodies.iter_mut().map(|body| store.send(frame, "water: ground", &mut body.ground)).collect(),
            bodies: frame.upload(&rows)?,
            squares: squares.map(|square| {
                let cascade = cascades[square];
                Vec4::new(cascade.axis.x, cascade.axis.y, cascade.per_metre, 0.0)
            }),
            repeats: surfaces.repeats,
            touch_count: touches.len() as u32,
            touches: frame.upload(&if touches.is_empty() { vec![0; Touch::SIZE] } else { bytes(touches) })?,
            rain: touches::rain(shot),
            ocean: self.ocean.as_ref().map_or(f32::MIN, |(below, _)| below.level),
            seconds: [seconds as f32, before as f32],
        }))
    }

    /// Adds the pass that wets the ground at the shores. It comes before the light.
    pub(crate) fn wet_ground<'f>(&self, frame: &mut Frame<'f>, stage: &Stage<'_, 'f>, water: &WaterFrame<'f>) {
        self.wet_ground.add(frame, stage, water);
    }

    /// The views of the sky that the water still needs, in the order of the sides of a cube.
    pub(crate) fn sky_views(&self, eye: Vec3) -> Option<[FrameView; 6]> {
        self.mirrors.sky_views(eye)
    }

    /// Takes the pictures of [`sky_views`](Self::sky_views).
    pub(crate) fn finish_sky<'f>(&mut self, frame: &mut Frame<'f>, pictures: &[TextureId<'f>]) {
        self.mirrors.finish_sky(frame, pictures);
    }

    /// The view of which calm water near the eye needs a picture, because it is a mirror.
    pub(crate) fn mirror_view(&self, view: &FrameView) -> Option<FrameView> {
        let number = calm_near(&self.bodies, view.eye())?;
        let is_seen = Surfaces::in_view(view, &self.bodies[number..=number]);
        (!is_seen.is_empty()).then(|| view.mirrored_at(self.bodies[number].body.level))
    }

    /// Adds the passes that draw all surfaces and falls in view over what is solid. `mirror` is made from
    /// [`mirror_view`](Self::mirror_view).
    pub(crate) fn surfaces<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        water: &WaterFrame<'f>,
        mirror: Option<Targets<'f>>,
    ) -> Result<(), RenderError> {
        let in_view = Surfaces::in_view(stage.view, &self.bodies);
        if in_view.is_empty() && !self.sheets.iter().any(|fall| fall.is_in_view(stage)) {
            return Ok(());
        }
        let calm = calm_near(&self.bodies, stage.view.eye()).zip(mirror);
        let mirrored = Mirrored { sky: self.mirrors.sky(frame), calm };
        let behind = Behind::new(frame, &stage.targets);
        if !in_view.is_empty() {
            self.surfaces.add(frame, stage, in_view, water, &behind, &mirrored)?;
        }
        self.falls.add(frame, stage, &self.sheets, &behind, &mirrored, (water.seconds[0], self.surfaces.ends));
        Ok(())
    }

    /// The water that the eye is in, if it is under water.
    pub(crate) fn depths_at(&self, eye: Vec3, area: &AreaSettings, light: &Light) -> Option<Depths> {
        if let Some((below, liquid)) = &self.ocean {
            let far = area.fog.map_or(light.sky() * 0.1, |fog| to_light(fog.color) * 0.8);
            let (level, drift) = (below.level, below.drift);
            return Some(Depths { level, liquid: *liquid, far, above: far * 9.0, drift, shafts: 1.0 });
        }
        let body = self.bodies.iter().find(|body| body.holds(eye))?;
        let liquid = body.liquid;
        let light = body.body.room_light.unwrap_or(light.sky() + light.sun() * light.sun_way().z.max(0.0));
        let lost = liquid.absorption + liquid.scattering;
        let far = light * liquid.scattering / lost * 0.5 + liquid.glow;
        let level = body.level_at(eye.truncate());
        Some(Depths { level, liquid, far, above: light, drift: Vec3::ZERO, shafts: 0.4 })
    }

    /// Adds the passes that draw the water between the eye and everything else.
    pub(crate) fn below<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        water: &WaterFrame<'f>,
        depths: &Depths,
    ) {
        self.below.add(frame, stage, water, depths);
    }
}

/// Rows as they lie in a buffer.
fn bytes<R: Row>(rows: &[R]) -> Vec<u8> {
    let mut bytes = vec![0; rows.len() * R::SIZE];
    for (row, bytes) in rows.iter().zip(bytes.chunks_exact_mut(R::SIZE)) {
        row.write(bytes);
    }
    bytes
}
