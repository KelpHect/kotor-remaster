//! The Classic frame: the picture that the original makes with the fixed functions of OpenGL.
//!
//! It is drawn with 8 bits for each colour and mixed as it is stored, without a conversion to light, because the original
//! does the same.

mod shadows;
mod show;
mod surface;

use ke_gpu::{BlendMode, Device, Format};
use ke_graph::{Extent, Frame, Pass, TextureId};
use ke_math::{Vec3, Vec4};

use crate::effects::{Bent, Effects, GrassPass, Onto, Quads};
use crate::scene::{Canvas, Piece, Scene, SceneTables, View};
use crate::shaders::effects::{QUADS_PS, grass::BLADES_PS};
use crate::{RenderError, Shot};
use shadows::Shadows;
use show::Show;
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
    show: Show,
}

impl Classic {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            surfaces: Surfaces::new(device)?,
            grass: GrassPass::new(device, &BLADES_PS, &[COLOR], DEPTH, BlendMode::Premultiplied)?,
            shadows: Shadows::new(device)?,
            quads: Quads::new(device, &QUADS_PS, COLOR, DEPTH)?,
            bent: Bent::new(device, COLOR, DEPTH)?,
            show: Show::new(device, output)?,
        })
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
        let view = View {
            camera: shot.moment_camera(),
            aspect: size.width as f32 / size.height as f32,
            fog: shot.after.area.fog,
        };
        let color = frame.texture("picture", COLOR, size);
        let depth = frame.texture("depth", DEPTH, size);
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
        if let Some(shadows) = scene.shadows() {
            self.shadows.add(frame, &canvas, &shadows)?;
        }
        self.surfaces.add(frame, "objects", &canvas, &draw(scene, scene.moving_pieces(view.camera.eye)), None)?;
        effects.list(&view.camera);
        effects.add(frame, &self.quads, &onto, scene.textures())?;
        self.bent.add(frame, &onto, scene, &tables)?;
        self.show.add(frame, color, output);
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
        let color = frame.texture("stage", COLOR, size);
        let depth = frame.texture("depth of the stage", DEPTH, size);
        let canvas = Canvas { tables, view: &view, color, depth };
        self.surfaces.add(frame, "stage", &canvas, &draw(scene, pieces.into_iter()), Some(Vec4::ZERO))?;
        effects.list_stage(stage, &camera);
        let see = |pass: &mut Pass<'_, 'f>| pass.constants(&view.constants());
        let onto = Onto { targets: &[color], depth, camera, see: &see };
        effects.add(frame, &self.quads, &onto, scene.textures())?;
        Ok(Some(color))
    }
}

fn draw(scene: &Scene, pieces: impl Iterator<Item = Piece>) -> Draw {
    let mut draw = Draw::default();
    pieces.for_each(|piece| draw.add(&piece, scene.material(piece.material)));
    draw
}
