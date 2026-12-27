//! The Remaster frame: the same scene as Classic, drawn as light that falls on surfaces.
//!
//! [`Remaster::add`] is the frame: a list of stages, each in a file of its own. A stage gets a [`Stage`], which holds what
//! all of them share, and declares in its passes which of the shared textures it reads and changes.
//!
//! - Everything is light: linear, in 16-bit floats. 1 is what a white wall shows in Classic in full light, and lamps are
//!   brighter. Only the last stage turns light into what a display shows.
//! - While things are mixed with the picture, it holds colours as the games store them ([`Mixing`]).
//! - Stages up to the anti-aliasing have the size of the drawing, those after it the size of the display.
//! - A picture can be made for any [`FrameView`], not only for the player's.

mod area_light;
mod behind;
mod blended;
mod bloom;
mod drawing;
mod fog;
mod fsr;
mod grid;
mod lamps;
mod light;
mod lighting;
mod mixing;
mod pieces;
mod places;
mod probes;
mod rooms;
mod settings;
mod shade;
mod sky;
mod solid;
mod survey;
mod targets;
mod temporal;
mod tone;
mod view;

use std::path::PathBuf;

use ke_frame::AreaSettings;
use ke_gpu::{BlendMode, Device, Filter, Format, Outside, SamplerDesc, SamplerIndex, Sampling};
use ke_graph::{Frame, FrameSize, History, Pass, TextureId};
use ke_math::Vec3;

use crate::effects::{Bent, Effects, GrassPass, Onto, Quads};
use crate::rows::Copies;
use crate::scene::{MeshKey, Scene, SceneTables, Tasks};
use crate::shaders::remaster::{GRASS_EDGES_PS, GRASS_PS, QUADS_PS};
use crate::shadows::ShadowEdges;
use crate::sky::{Glare, Heaven, HeavenFrame};
use crate::water::{Water, WaterFrame};
use crate::{RenderError, Shot};
use blended::Blended;
use bloom::Bloom;
use fog::FogPass;
use fsr::Fsr;
use grid::{Grid, GridTable};
use lamps::LampPass;
use lighting::Lighting;
use mixing::Mixing;
use pieces::Pieces;
use probes::{ProbePass, Probes};
use shade::ShadePass;
use sky::Sky;
use solid::Solid;
use survey::{Knowledge, Survey};
use temporal::Temporal;
use tone::Tone;
use view::Cameras;

pub use area_light::{AreaLight, Sun};
pub(crate) use behind::Behind;
pub use drawing::DrawingSize;
pub(crate) use drawing::Measured;
pub(crate) use light::{Light, LightConstants, to_light};
pub use settings::{Antialiasing, RemasterSettings};
pub(crate) use targets::Targets;
pub(crate) use view::{FrameView, ViewConstants};

/// The stages of the Remaster frame.
#[derive(Debug)]
pub(crate) struct Remaster {
    device: Device,
    cameras: Cameras,
    depths: History,
    survey: Survey,
    /// The sun and the sky of the area.
    area_light: AreaLight,
    grid: GridTable,
    /// Smooth, and ends at the edges.
    ends: SamplerIndex,
    probes: ProbePass,
    lamps: LampPass,
    solid: Solid,
    grass: GrassPass,
    water: Water,
    shade: ShadePass,
    /// How shadows look. `None` draws none.
    shadows: Option<ShadowEdges>,
    lighting: Lighting,
    /// The sky of ours, and that of the original.
    heaven: Heaven,
    glare: Glare,
    sky: Sky,
    fog: FogPass,
    mixing: Mixing,
    blended: Blended,
    grass_edges: GrassPass,
    quads: Quads,
    bent: Bent,
    temporal: Temporal,
    fsr: Fsr,
    bloom: Bloom,
    tone: Tone,
}

/// What the stages of one picture share.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stage<'a, 'f> {
    pub(crate) tables: SceneTables<'f>,
    pub(crate) view: &'a FrameView,
    pub(crate) light: &'a Light<'f>,
    /// The sky of ours, where the area has one.
    pub(crate) heaven: Option<HeavenFrame<'f>>,
    pub(crate) targets: Targets<'f>,
}

/// What the light of a picture is made of besides the lamps: the grid, the probes if there are any yet, and the sky.
type Around<'f> = (Grid<'f>, Option<Probes<'f>>, Option<HeavenFrame<'f>>);

ke_gpu::shader_data! {
    /// `PassConstants` in `pass.hlsli`.
    pub(crate) struct PassConstants {
        view: ViewConstants,
        light: LightConstants,
    }
}

impl<'f> Stage<'_, 'f> {
    /// Lets the shaders of a pass see and light things: with this in `b2` they have `pass.view` and `pass.light`.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) {
        let light = self.light.read_in(pass);
        pass.constants(&PassConstants { view: self.view.constants(), light });
    }
}

impl Remaster {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        let ends = device.sampler(SamplerDesc {
            filter: Filter::Linear,
            outside: [Outside::Clamp; 2],
            sampling: Sampling::Value,
        })?;
        Ok(Self {
            device: device.clone(),
            cameras: Cameras::default(),
            depths: Targets::depths(),
            survey: Survey::new()?,
            area_light: AreaLight::default(),
            grid: GridTable::new(),
            ends,
            probes: ProbePass::new(device)?,
            lamps: LampPass::new(device)?,
            solid: Solid::new(device)?,
            grass: GrassPass::new(device, &GRASS_PS, &Targets::SOLID, Targets::DEPTH, BlendMode::Opaque, 1)?,
            water: Water::new(device)?,
            shade: ShadePass::new(device)?,
            shadows: Some(ShadowEdges::Hard),
            lighting: Lighting::new(device)?,
            heaven: Heaven::new(device)?,
            glare: Glare::new(device)?,
            sky: Sky::new(device)?,
            fog: FogPass::new(device)?,
            mixing: Mixing::new(device)?,
            blended: Blended::new(device)?,
            grass_edges: GrassPass::new(
                device,
                &GRASS_EDGES_PS,
                &[Targets::PICTURE],
                Targets::DEPTH,
                BlendMode::Premultiplied,
                1,
            )?,
            quads: Quads::new(device, &QUADS_PS, &[Targets::PICTURE, Targets::MASK], Targets::DEPTH, 1)?,
            bent: Bent::new(device, Targets::PICTURE, Targets::DEPTH, 1)?,
            temporal: Temporal::new(device, ends)?,
            fsr: Fsr::new(device)?,
            bloom: Bloom::new(device)?,
            tone: Tone::new(device, output)?,
        })
    }

    /// Draws shadows like this from the next frame on, or none.
    pub(crate) fn set_shadows(&mut self, edges: Option<ShadowEdges>) {
        self.shadows = edges;
    }

    /// Takes AMD's libraries for [`Antialiasing::Fsr`] from this folder.
    pub(crate) fn set_fsr(&mut self, folder: PathBuf) {
        self.fsr.set_folder(folder);
    }

    /// Whether everything is there that the pictures of an area need besides its models and textures.
    pub(crate) fn is_complete(&self) -> bool {
        self.survey.is_complete() && self.probes.is_complete() && self.fsr.is_complete()
    }

    /// Adds the passes that draw a shot into `output`.
    #[expect(clippy::too_many_arguments, reason = "all of them make the picture")]
    pub(crate) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        effects: &mut Effects,
        shot: &Shot<'_>,
        settings: &RemasterSettings,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        let area = &shot.after.area;
        let layers = scene.layers();
        if let Some(Knowledge { light, grid, probes, sky }) = self.survey.enter(&layers, area.layout) {
            self.area_light = light;
            self.grid.set(grid);
            self.probes.set_places(probes)?;
            self.heaven.enter(sky)?;
        }
        let mut copies = Copies::default();
        let grid = self.grid.send(&self.device, frame, &mut copies)?;
        copies.add_pass(frame);
        let heaven = self.heaven.begin(frame, settings.hour);
        if scene.is_complete() {
            self.add_probe(frame, scene, tables, area, (grid, heaven))?;
        }
        let probes = self.probes.finished(frame);

        let size = FrameSize { drawing: frame.drawing(), display: frame.display() };
        let wants_fsr = match settings.antialiasing {
            Antialiasing::Off | Antialiasing::Temporal => {
                self.fsr.forget();
                false
            }
            Antialiasing::Fsr => true,
            Antialiasing::Best => size.drawing != size.display,
        };
        let has_fsr = wants_fsr && self.fsr.is_ready(size.display);
        if !has_fsr {
            self.fsr.rest();
        }
        let gathers = settings.antialiasing != Antialiasing::Off;
        let (view, past) = self.cameras.next(shot, size, gathers);
        let targets = Targets::new(frame, size.drawing, &mut self.depths, past)?;
        let light = self.light(frame, scene, area, &view, (grid, probes, heaven))?;
        self.water.enter(&layers, area.layout)?;
        let depths = self.water.depths_at(view.eye(), area, &light);
        // Under water it is the water that hides what is far away.
        let light = if depths.is_some() { light.without_fog() } else { light };
        let stage = Stage { tables, view: &view, light: &light, heaven, targets };
        let water = self.water.begin(frame, shot)?;
        let replaced = self.water.replaced().to_vec();
        let pieces = Pieces::sort(scene, view.eye(), &replaced);

        self.add_solid_things(frame, &stage, &pieces, water.as_ref(), Some((effects, scene)))?;
        self.fog.add(frame, &stage);
        if let Some(water) = &water {
            if scene.is_complete() {
                self.add_sky_for_water(frame, scene, tables, area, (grid, heaven), view.eye())?;
            }
            let mirror = match self.water.mirror_view(&view) {
                Some(view) => {
                    Some(self.add_mirror(frame, scene, tables, area, &view, (grid, probes, heaven), &replaced)?)
                }
                None => None,
            };
            self.water.surfaces(frame, &stage, water, mirror)?;
        }
        let picture = stage.targets.picture;
        let camera = shot.moment_camera();
        let see = |pass: &mut Pass<'_, 'f>| stage.read_in(pass);
        let onto = Onto { targets: &[picture], depth: stage.targets.depth, camera, see: &see };
        let has_effects = effects.list(&camera) || effects.has_grass();
        if has_effects || !pieces.blended.is_empty() {
            // In between, the picture holds colours as the games store them, for everything that is mixed with it.
            self.mixing.start(frame, picture);
            effects.add_grass(frame, &self.grass_edges, &onto, scene)?;
            self.blended.add(frame, &stage, &pieces.blended)?;
            let onto = Onto { targets: &[picture, stage.targets.mask], ..onto };
            effects.add(frame, &self.quads, &onto, scene.textures())?;
            self.mixing.end(frame, picture);
        }
        self.bent.add(frame, &onto, scene, &tables, None)?;
        if let (Some(water), Some(depths)) = (&water, &depths) {
            self.water.below(frame, &stage, water, depths);
        }
        // What follows has the size of the display.
        let smooth = if has_fsr { self.fsr.add(frame, &view, &targets, shot.seconds) } else { None };
        let picture = match smooth {
            Some(smooth) => smooth,
            None if gathers => self.temporal.add(frame, &view, &targets, past)?,
            None => picture,
        };
        let bloom = self.bloom.add(frame, picture, settings.exposure.exp2());
        let lens = (shot.seconds, settings.glare);
        let glare = self.glare.add(frame, heaven.as_ref(), &view, &stage.targets, lens)?;
        self.tone.add(frame, picture, bloom, &glare, settings, output);
        Ok(())
    }

    /// Draws what hides everything behind it, with its light, and the sky. That is all there is in a mirror or a probe. Water,
    /// and grass and shadows from `own`, are for the player's picture alone.
    fn add_solid_things<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        pieces: &Pieces,
        water: Option<&WaterFrame<'f>>,
        own: Option<(&mut Effects, &Scene)>,
    ) -> Result<(), RenderError> {
        self.solid.add(frame, stage, &pieces.solid)?;
        if let Some(water) = water {
            self.water.wet_ground(frame, stage, water);
        }
        let is_own = own.is_some();
        let mut shade = None;
        if let Some((effects, scene)) = own {
            let see = |pass: &mut Pass<'_, 'f>| stage.read_in(pass);
            let targets = stage.targets.solid();
            let onto = Onto { targets: &targets, depth: stage.targets.depth, camera: stage.view.camera(), see: &see };
            effects.add_grass(frame, &self.grass, &onto, scene)?;
            if let Some(edges) = self.shadows
                && let Some(shadows) = scene.shadows()
            {
                shade = Some(self.shade.add(frame, stage, &shadows, edges)?);
            }
        }
        // The place of decals, and of light that is worked out on the screen.
        self.lighting.add(frame, stage, water, shade);
        let Some(heaven) = &stage.heaven else { return self.sky.add(frame, stage, &pieces.sky) };
        self.heaven.draw(frame, stage, heaven, is_own);
        if heaven.land().is_some() { self.sky.add(frame, stage, &pieces.sky) } else { Ok(()) }
    }

    /// The light in a picture.
    fn light<'f>(
        &self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        area: &AreaSettings,
        view: &FrameView,
        (grid, probes, heaven): Around<'f>,
    ) -> Result<Light<'f>, RenderError> {
        let lamps = self.lamps.add(frame, view, scene.lamps(), probes.as_ref())?;
        Ok(Light::new(area, &self.area_light, heaven.as_ref(), grid, lamps, probes, self.ends))
    }

    /// Draws what calm water mirrors. There is no water in it.
    #[expect(clippy::too_many_arguments, reason = "all of them make the picture")]
    fn add_mirror<'f>(
        &self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        area: &AreaSettings,
        view: &FrameView,
        around: Around<'f>,
        replaced: &[MeshKey],
    ) -> Result<Targets<'f>, RenderError> {
        let light = self.light(frame, scene, area, view, around)?;
        let stage =
            Stage { tables, view, light: &light, heaven: around.2, targets: Targets::of_a_part(frame, view.size()) };
        let pieces = Pieces::sort(scene, view.eye(), replaced);
        self.add_solid_things(frame, &stage, &pieces, None, None)?;
        self.fog.add(frame, &stage);
        Ok(stage.targets)
    }

    /// Takes the pictures of the sky that the open sea mirrors, if they are still missing.
    fn add_sky_for_water<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        area: &AreaSettings,
        (grid, heaven): (Grid<'f>, Option<HeavenFrame<'f>>),
        eye: Vec3,
    ) -> Result<(), RenderError> {
        let Some(views) = self.water.sky_views(eye) else { return Ok(()) };
        let pieces = Pieces { solid: Tasks::default(), ..Pieces::of_rooms(scene) };
        let mut sides = Vec::with_capacity(views.len());
        for view in &views {
            let light = self.light(frame, scene, area, view, (grid, None, heaven))?;
            let stage = Stage { tables, view, light: &light, heaven, targets: Targets::of_a_part(frame, view.size()) };
            self.add_solid_things(frame, &stage, &pieces, None, None)?;
            sides.push(stage.targets.picture);
        }
        self.water.finish_sky(frame, &sides);
        Ok(())
    }

    /// Takes the pictures for the next probe, if one still needs them.
    fn add_probe<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        area: &AreaSettings,
        (grid, heaven): (Grid<'f>, Option<HeavenFrame<'f>>),
    ) -> Result<(), RenderError> {
        let Some(views) = self.probes.next_views() else { return Ok(()) };
        let pieces = Pieces::of_rooms(scene);
        let mut sides = Vec::with_capacity(views.len());
        for view in &views {
            let light = self.light(frame, scene, area, view, (grid, None, heaven))?;
            let stage = Stage { tables, view, light: &light, heaven, targets: Targets::of_a_part(frame, view.size()) };
            self.add_solid_things(frame, &stage, &pieces, None, None)?;
            sides.push(stage.targets);
        }
        let sides = sides.try_into().unwrap_or_else(|_| unreachable!("a cube has six sides"));
        self.probes.finish(frame, &views[0], &sides);
        Ok(())
    }
}
