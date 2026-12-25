//! The Remaster frame: the same scene as Classic, drawn as light that falls on surfaces.
//!
//! [`Remaster::add`] is the frame: a list of stages, each in a file of its own. A stage gets a [`Stage`], which holds what
//! all of them share, and declares in its passes which of the shared textures it reads and changes.
//!
//! - Everything is light: linear, in 16-bit floats. 1 is what a white wall shows in Classic in full light, and lamps are
//!   brighter. Only the last stage turns light into what a display shows.
//! - Stages up to the anti-aliasing have the size of the drawing, those after it the size of the display.
//! - A picture can be made for any [`FrameView`], not only for the player's.

mod area_light;
mod blended;
mod fog;
mod light;
mod lighting;
mod pieces;
mod settings;
mod sky;
mod solid;
mod targets;
mod tone;
mod view;

use ke_gpu::{Device, Format};
use ke_graph::{Extent, Frame, TextureId};

use crate::scene::{Scene, SceneTables};
use crate::{RenderError, Shot};
use blended::Blended;
use fog::FogPass;
use light::{Light, LightConstants};
use lighting::Lighting;
use pieces::Pieces;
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
    light: LightFile,
    solid: Solid,
    lighting: Lighting,
    sky: Sky,
    fog: FogPass,
    blended: Blended,
    tone: Tone,
}

/// What the stages of one picture share.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stage<'a, 'f> {
    pub(crate) tables: SceneTables<'f>,
    pub(crate) view: &'a FrameView,
    pub(crate) light: &'a Light,
    pub(crate) targets: Targets<'f>,
}

ke_gpu::shader_data! {
    /// `PassConstants` in `pass.hlsli`.
    pub(crate) struct PassConstants {
        view: ViewConstants,
        light: LightConstants,
    }
}

impl Stage<'_, '_> {
    /// What the shaders of a stage find in `b2`.
    pub(crate) fn constants(&self) -> PassConstants {
        PassConstants { view: self.view.constants(), light: self.light.constants() }
    }
}

impl Remaster {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            cameras: Cameras::default(),
            light: LightFile::default(),
            solid: Solid::new(device)?,
            lighting: Lighting::new(device)?,
            sky: Sky::new(device)?,
            fog: FogPass::new(device)?,
            blended: Blended::new(device)?,
            tone: Tone::new(device, output)?,
        })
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
        let size: Extent = frame.drawing();
        let view = self.cameras.next(shot, size);
        self.light.enter(&scene.layers(), shot.after.area.layout);
        let light = Light::of(&shot.after.area, &self.light.now);
        let stage = Stage { tables, view: &view, light: &light, targets: Targets::new(frame, size) };
        let pieces = Pieces::sort(scene, view.eye());

        self.solid.add(frame, &stage, &pieces.solid)?;
        // The place of wet ground, decals, shadows, and of light that is worked out on the screen.
        self.lighting.add(frame, &stage);
        self.sky.add(frame, &stage, &pieces.sky)?;
        self.fog.add(frame, &stage);
        // The place of water.
        self.blended.add(frame, &stage, &pieces.blended)?;
        // The place of particles, blades, and the view from below water.
        // The place of anti-aliasing and upscaling. What follows has the size of the display.
        self.tone.add(frame, stage.targets.picture, settings, output);
        Ok(())
    }
}
