use std::collections::HashMap;
use std::sync::Arc;

use ke_assets::{Assets, Handle, State, Texture as Asset};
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
    /// Its place in the program's one list of what shaders see.
    pub(crate) view: ViewIndex,
    /// How its settings want it read.
    pub(crate) sampler: SamplerIndex,
    /// Keeps the view alive.
    _texture: Texture,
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
        let texture = loader.texture(&assets.name(handle), &asset, &data)?;
        let outside = asset.settings.clamp.map(|ends| if ends { Outside::Clamp } else { Outside::Repeat });
        let filter = if asset.settings.filter { Filter::Linear } else { Filter::Nearest };
        let sampler = device.sampler(SamplerDesc { filter, outside, sampling: Sampling::Value })?;
        let view = texture.sampled_view().unwrap_or(ViewIndex::NONE);
        self.0.insert(handle, Loaded { asset, view, sampler, _texture: texture });
        Ok(())
    }
}
