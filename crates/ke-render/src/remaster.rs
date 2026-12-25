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
mod blended;
mod bloom;
mod fog;
mod lamps;
mod light;
mod lighting;
mod mixing;
mod pieces;
mod places;
mod probes;
mod settings;
mod sky;
mod solid;
mod targets;
mod tone;
mod view;

use ke_frame::AreaSettings;
use ke_gpu::{Device, Filter, Format, Outside, SamplerDesc, SamplerIndex, Sampling};
use ke_graph::{Extent, Frame, Pass, TextureId};

use crate::scene::{Scene, SceneTables};
use crate::{RenderError, Shot};
use blended::Blended;
use bloom::Bloom;
use fog::FogPass;
use lamps::LampPass;
use light::{Light, LightConstants};
use lighting::Lighting;
use mixing::Mixing;
use pieces::Pieces;
use probes::{ProbePass, Probes};
use sky::Sky;
use solid::Solid;
use targets::Targets;
use tone::Tone;
use view::{Cameras, FrameView, ViewConstants};

use area_light::LightFile;
pub use area_light::{AreaLight, Sun};
pub use settings::RemasterSettings;

/// The stages of the Remaster frame.
#[derive(Debug)]
pub(crate) struct Remaster {
    cameras: Cameras,
    /// The sun and the sky of the area.
    area_light: LightFile,
    /// Smooth, and ends at the edges.
    ends: SamplerIndex,
    probes: ProbePass,
    lamps: LampPass,
    solid: Solid,
    lighting: Lighting,
    sky: Sky,
    fog: FogPass,
    mixing: Mixing,
    blended: Blended,
    bloom: Bloom,
    tone: Tone,
}

/// What the stages of one picture share.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stage<'a, 'f> {
    pub(crate) tables: SceneTables<'f>,
    pub(crate) view: &'a FrameView,
    pub(crate) light: &'a Light<'f>,
    pub(crate) targets: Targets<'f>,
}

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
        Ok(Self {
            cameras: Cameras::default(),
            area_light: LightFile::default(),
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
            probes: ProbePass::new(device)?,
            lamps: LampPass::new(device)?,
            solid: Solid::new(device)?,
            lighting: Lighting::new(device)?,
            sky: Sky::new(device)?,
            fog: FogPass::new(device)?,
            mixing: Mixing::new(device)?,
            blended: Blended::new(device)?,
            bloom: Bloom::new(device)?,
            tone: Tone::new(device, output)?,
        })
    }

    /// Whether everything is there that the pictures of an area need besides its models and textures.
    pub(crate) fn is_complete(&self) -> bool {
        self.probes.is_complete()
    }

    /// Adds the passes that draw a shot into `output`.
    pub(crate) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        shot: &Shot<'_>,
        settings: &RemasterSettings,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        let area = &shot.after.area;
        let layers = scene.layers();
        self.area_light.enter(&layers, area.layout);
        self.probes.enter(area.layout, &layers)?;
        if scene.is_complete() {
            self.add_probe(frame, scene, tables, area)?;
        }
        let probes = self.probes.finished(frame);

        let size: Extent = frame.drawing();
        let view = self.cameras.next(shot, size);
        let light = self.light(frame, scene, area, &view, probes)?;
        let stage = Stage { tables, view: &view, light: &light, targets: Targets::new(frame, size) };
        let pieces = Pieces::sort(scene, view.eye());

        self.add_solid_things(frame, &stage, &pieces)?;
        self.fog.add(frame, &stage);
        // The place of water.
        let picture = stage.targets.picture;
        if !pieces.blended.is_empty() {
            // In between, the picture holds colours as the games store them, for everything that is mixed with it.
            self.mixing.start(frame, picture);
            self.blended.add(frame, &stage, &pieces.blended)?;
            // The place of particles, blades and flares.
            self.mixing.end(frame, picture);
        }
        // The place of the view from below water, and of anti-aliasing and upscaling. What follows has the size of the display.
        let bloom = self.bloom.add(frame, picture, settings.exposure.exp2());
        self.tone.add(frame, picture, bloom, settings, output);
        Ok(())
    }

    /// Draws what hides everything behind it, with its light, and the sky. That is all there is in a mirror or a probe.
    fn add_solid_things<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        pieces: &Pieces,
    ) -> Result<(), RenderError> {
        self.solid.add(frame, stage, &pieces.solid)?;
        // The place of wet ground, decals, shadows, and of light that is worked out on the screen.
        self.lighting.add(frame, stage);
        self.sky.add(frame, stage, &pieces.sky)
    }

    /// The light in a picture.
    fn light<'f>(
        &self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        area: &AreaSettings,
        view: &FrameView,
        probes: Option<Probes<'f>>,
    ) -> Result<Light<'f>, RenderError> {
        let lamps = self.lamps.add(frame, view, scene.lamps(), probes.as_ref())?;
        Ok(Light::new(area, &self.area_light.now, lamps, probes, self.ends))
    }

    /// Takes the pictures for the next probe, if one still needs them.
    fn add_probe<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        area: &AreaSettings,
    ) -> Result<(), RenderError> {
        let Some(views) = self.probes.next_views() else { return Ok(()) };
        let pieces = Pieces::of_rooms(scene);
        let mut sides = Vec::with_capacity(views.len());
        for view in &views {
            let light = self.light(frame, scene, area, view, None)?;
            let stage = Stage { tables, view, light: &light, targets: Targets::new(frame, view.size()) };
            self.add_solid_things(frame, &stage, &pieces)?;
            sides.push(stage.targets);
        }
        let sides = sides.try_into().unwrap_or_else(|_| unreachable!("a cube has six sides"));
        self.probes.finish(frame, &views[0], &sides);
        Ok(())
    }
}
