use std::collections::HashMap;
use std::sync::Arc;

use ke_assets::{Assets, Handle, State, Texture as Asset};
use ke_formats::ProcedureKind;
use ke_gpu::{Device, Filter, Outside, SamplerDesc, SamplerIndex, Sampling, Texture, ViewIndex};

use super::loader::Loader;
use crate::RenderError;

/// The textures that are on the graphics card.
#[derive(Debug, Default)]
pub(crate) struct Textures(HashMap<Handle<Asset>, Loaded>);

/// A texture on the graphics card.
#[derive(Debug)]
pub(crate) struct Loaded {
    /// What is known of it besides its pixels.
    pub(crate) asset: Arc<Asset>,
    /// Its place in the program's one list of what shaders see. Of an animation the first picture.
    pub(crate) view: ViewIndex,
    /// How its settings want it read.
    pub(crate) sampler: SamplerIndex,
    /// The pictures of an animation, or one.
    pictures: Vec<Texture>,
    /// For how many steps of the game each picture of an animation stays.
    steps: u64,
}

impl Loaded {
    pub(crate) fn is_animated(&self) -> bool {
        self.pictures.len() > 1
    }

    /// What it shows in a step of the game.
    pub(crate) fn view_in(&self, step: u64) -> ViewIndex {
        let picture = &self.pictures[(step / self.steps) as usize % self.pictures.len()];
        picture.sampled_view().unwrap_or(ViewIndex::NONE)
    }
}

/// For how many steps a picture of an animation stays. The original adds up the time since the last picture until it is
/// longer than it should be, and then starts at 0 (K1 0x00460970).
fn steps_for_picture(pictures_per_second: f32) -> u64 {
    /// The longest that is counted: a minute.
    const LONGEST: u64 = 3600;
    let mut time = 0.0_f32;
    let is_over = |_: &u64| {
        time += 1.0 / f32::from(ke_anim::STEPS_PER_SECOND);
        f64::from(time) > 1.0 / f64::from(pictures_per_second)
    };
    (1..LONGEST).find(is_over).unwrap_or(LONGEST)
}

impl Textures {
    pub(crate) fn get(&self, handle: Handle<Asset>) -> Option<&Loaded> {
        self.0.get(&handle)
    }

    /// Brings a texture up to date with its asset.
    ///
    /// One that is missing or broken isn't there: the original draws such a mesh as if it had no texture (K1 0x00420970).
    pub(crate) fn update(
        &mut self,
        handle: Handle<Asset>,
        assets: &Assets,
        device: &Device,
        loader: &mut Loader,
    ) -> Result<(), RenderError> {
        let State::Ready(asset) = assets.get(handle) else {
            self.0.remove(&handle);
            return Ok(());
        };
        // Without data it is the one that is here already.
        let Some(data) = assets.take_data(handle) else { return Ok(()) };
        let pictures = loader.textures(&assets.name(handle), &asset, &data)?;
        let outside = asset.settings.clamp.map(|ends| if ends { Outside::Clamp } else { Outside::Repeat });
        let filter = if asset.settings.filter { Filter::Linear } else { Filter::Nearest };
        let sampler = device.sampler(SamplerDesc { filter, outside, sampling: Sampling::Value })?;
        let view = pictures.first().and_then(Texture::sampled_view).unwrap_or(ViewIndex::NONE);
        let steps = match asset.settings.procedure.as_ref().map(|procedure| procedure.kind) {
            Some(ProcedureKind::Cycle { fps }) => steps_for_picture(fps),
            _ => 1,
        };
        self.0.insert(handle, Loaded { asset, view, sampler, pictures, steps });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_stays_longer_than_its_time() {
        // Four times a sixtieth, in single precision, is a little more than a fifteenth.
        assert_eq!([15.0, 25.0, 100.0].map(steps_for_picture), [4, 3, 1]);
        assert_eq!(steps_for_picture(0.0), 3600, "it doesn't move");
    }
}
