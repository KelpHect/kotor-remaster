//! The Classic frame: the picture that the original makes with the fixed functions of OpenGL.
//!
//! It is drawn with 8 bits for each colour and mixed as it is stored, without a conversion to light, because the original
//! does the same.

mod shadows;
mod show;
mod smooth;
mod soft_shadows;
mod surface;

use ke_gpu::{BlendMode, Device, Format};
use ke_graph::{Extent, Frame, Pass, Shape, TextureId};
use ke_math::{Vec3, Vec4};

use crate::effects::{Bent, Effects, GrassPass, Onto, Quads};
use crate::scene::{Canvas, Piece, Scene, SceneTables, View};
use crate::shaders::effects::{QUADS_PS, grass::BLADES_PS};
use crate::{RenderError, Shot};
use shadows::Shadows;
use show::Show;
use smooth::Smooth;
use surface::{Draw, Surfaces};

/// How the picture is stored while it is drawn.
pub(crate) const COLOR: Format = Format::Rgba8Unorm;
pub(crate) const DEPTH: Format = Format::D32Float;

/// The passes of the Classic frame.
#[derive(Debug)]
pub(crate) struct Classic {
    surfaces: Surfaces,
    grass: GrassPass,
    shadows: Shadows,
    quads: Quads,
    bent: Bent,
    smooth: Smooth,
    show: Show,
    /// How many samples each pixel has while it is drawn.
    samples: u8,
    /// How shadows look. `None` draws none.
    edges: Option<ShadowEdges>,
}

/// How shadows look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShadowEdges {
    Hard,
    Soft,
}

impl Classic {
    /// Draws with this many samples in each pixel, which the card has to offer.
    pub(crate) fn new(device: &Device, output: Format, samples: u8) -> Result<Self, RenderError> {
        Ok(Self {
            surfaces: Surfaces::new(device, samples)?,
            grass: GrassPass::new(device, &BLADES_PS, &[COLOR], DEPTH, BlendMode::Premultiplied, samples)?,
            shadows: Shadows::new(device, samples)?,
            quads: Quads::new(device, &QUADS_PS, COLOR, DEPTH, samples)?,
            bent: Bent::new(device, COLOR, DEPTH, samples)?,
            smooth: Smooth::new(device)?,
            show: Show::new(device, output)?,
            samples,
            edges: Some(ShadowEdges::Hard),
        })
    }

    /// Draws shadows like this from the next frame on, or none.
    pub(crate) fn set_shadows(&mut self, edges: Option<ShadowEdges>) {
        self.edges = edges;
    }

    /// Adds the passes that draw a shot into `output`, in the order of the original (K1 0x004514f0).
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        effects: &mut Effects,
        shot: &Shot<'_>,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        let size = frame.drawing();
        let shape = Shape { samples: self.samples, ..size.into() };
        let view = View {
            camera: shot.moment_camera(),
            aspect: size.width as f32 / size.height as f32,
            fog: shot.after.area.fog,
        };
        let color = frame.texture("picture", COLOR, shape);
        let depth = frame.texture("depth", DEPTH, shape);
        let canvas = Canvas { tables, view: &view, color, depth };
        // The original fills the picture with the colour of the fog (K1 0x0045bea0).
        let background = view.fog.map_or(Vec3::ZERO, |fog| fog.color);
        self.surfaces.add(
            frame,
            "rooms",
            &canvas,
            &draw(scene, scene.solid_pieces().iter().copied()),
            Some(background.extend(1.0)),
        )?;
        let see = |pass: &mut Pass<'_, 'f>| pass.constants(&view.constants());
        let onto = Onto { targets: &[color], depth, camera: view.camera, see: &see };
        effects.add_grass(frame, &self.grass, &onto, scene)?;
        if let Some(edges) = self.edges
            && let Some(shadows) = scene.shadows()
        {
            self.shadows.add(frame, &canvas, &shadows, edges == ShadowEdges::Soft)?;
        }
        self.surfaces.add(frame, "objects", &canvas, &draw(scene, scene.moving_pieces(view.camera.eye)), None)?;
        effects.list(&view.camera);
        effects.add(frame, &self.quads, &onto, scene.textures())?;
        let behind = (self.samples > 1 && !scene.bent_pieces().is_empty()).then(|| self.smooth.add(frame, color));
        self.bent.add(frame, &onto, scene, &tables, behind)?;
        let smooth = self.smooth.add(frame, color);
        self.show.add(frame, smooth, output);
        Ok(())
    }

    /// Adds the passes that draw a stage of the interface, and returns its picture. Its colours are multiplied with their
    /// alpha, and it is empty where nothing stands. There is no picture before the stage has its camera.
    pub(crate) fn add_stage<'f>(
        &self,
        frame: &mut Frame<'f>,
        scene: &Scene,
        tables: SceneTables<'f>,
        effects: &mut Effects,
        stage: usize,
        size: Extent,
    ) -> Result<Option<TextureId<'f>>, RenderError> {
        let Some((camera, pieces)) = scene.stage(stage) else { return Ok(None) };
        let view = View { camera, aspect: size.width as f32 / size.height as f32, fog: None };
        let shape = Shape { samples: self.samples, ..size.into() };
        let color = frame.texture("stage", COLOR, shape);
        let depth = frame.texture("depth of the stage", DEPTH, shape);
        let canvas = Canvas { tables, view: &view, color, depth };
        self.surfaces.add(frame, "stage", &canvas, &draw(scene, pieces.into_iter()), Some(Vec4::ZERO))?;
        effects.list_stage(stage, &camera);
        let see = |pass: &mut Pass<'_, 'f>| pass.constants(&view.constants());
        let onto = Onto { targets: &[color], depth, camera, see: &see };
        effects.add(frame, &self.quads, &onto, scene.textures())?;
        Ok(Some(self.smooth.add(frame, color)))
    }
}

fn draw(scene: &Scene, pieces: impl Iterator<Item = Piece>) -> Draw {
    let mut draw = Draw::default();
    pieces.for_each(|piece| draw.add(&piece, scene.material(piece.material)));
    draw
}
