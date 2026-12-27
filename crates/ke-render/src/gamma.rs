use ke_formats::Game;
use ke_gpu::{BlendMode, Device, Format, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame, TextureId, fullscreen_pipeline};

use crate::RenderError;
use crate::shaders::GAMMA_PS;

/// Makes everything on the display brighter or darker: the world, the screens and movies.
#[derive(Debug)]
pub(crate) struct Gamma {
    pipeline: Pipeline,
    output: Format,
    /// To which power each colour goes, unless nothing would change.
    exponent: Option<f32>,
}

shader_data! {
    struct Push {
        picture: ViewIndex,
        exponent: f32,
    }
}

impl Gamma {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        let pipeline = fullscreen_pipeline(device, "gamma", &GAMMA_PS, &[output], BlendMode::Opaque)?;
        Ok(Self { pipeline, output, exponent: None })
    }

    /// Takes the setting of the player, from 0 to 100.
    pub(crate) fn set(&mut self, setting: u8, game: Game) {
        let exponent = exponent(setting, game);
        // In the middle of K1's slider no colour changes by more than a step of 255.
        self.exponent = Some(exponent).filter(|exponent| (exponent - 1.0).abs() > 0.01);
    }

    /// Where to draw what is shown on `output` in the end.
    pub(crate) fn canvas<'f>(&self, frame: &mut Frame<'f>, output: TextureId<'f>) -> TextureId<'f> {
        match self.exponent {
            Some(_) => frame.texture("before gamma", self.output, frame.size_of(output)),
            None => output,
        }
    }

    /// Adds the pass that brings the [`canvas`](Self::canvas) to `output`.
    pub(crate) fn add<'f>(&self, frame: &mut Frame<'f>, canvas: TextureId<'f>, output: TextureId<'f>) {
        let Some(exponent) = self.exponent else { return };
        let mut pass = frame.pass("gamma");
        let push = Push { picture: pass.read(canvas), exponent };
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.pipeline, &push);
    }
}

/// K1 0x0061d590, K2 0x007bbf90, where every place of the slider is brighter by 15.
fn exponent(setting: u8, game: Game) -> f32 {
    const DARKEST: f32 = 2.0;
    const BRIGHTEST: f32 = 0.23;
    let setting = match game {
        Game::K1 => setting,
        Game::K2 => (setting + 15).min(100),
    };
    DARKEST - f32::from(setting) / 100.0 * (DARKEST - BRIGHTEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_goes_from_dark_to_bright() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} {b}");
        near(exponent(0, Game::K1), 2.0);
        near(exponent(57, Game::K1), 0.9911);
        near(exponent(100, Game::K1), 0.23);
        near(exponent(0, Game::K2), 1.7345);
        near(exponent(57, Game::K2), 0.7256);
        near(exponent(90, Game::K2), 0.23);
    }
}
