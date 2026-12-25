use ke_assets::Assets;
use ke_gpu::{Device, Format};
use ke_graph::{Frame, TextureId};

use crate::classic::Classic;
use crate::scene::Scene;
use crate::{RenderError, Shot};

/// Draws frames of a world. One serves the whole program.
#[derive(Debug)]
pub struct Renderer {
    scene: Scene,
    classic: Classic,
}

impl Renderer {
    /// The bytes that the frames on their way send to the graphics card together, at most: for
    /// [`Graph::new`](ke_graph::Graph::new).
    pub const UPLOAD_BYTES: u64 = 64 << 20;

    /// Prepares everything that doesn't depend on the world. `output` is the format of the pictures.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects a shader, or memory runs out.
    pub fn new(device: &Device, assets: Assets, output: Format) -> Result<Self, RenderError> {
        Ok(Self { scene: Scene::new(device, assets)?, classic: Classic::new(device, output)? })
    }

    /// Adds the passes that draw `shot` into `output`.
    ///
    /// What isn't loaded yet is left out. It is there in a later frame.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        shot: &Shot<'_>,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        self.scene.update(shot)?;
        let tables = self.scene.send(frame, shot.seconds)?;
        self.classic.add(frame, &self.scene, tables, shot, output)
    }

    /// Whether everything that the last frame should have shown is loaded, or known to be missing.
    pub fn is_complete(&self) -> bool {
        self.scene.is_complete()
    }
}
