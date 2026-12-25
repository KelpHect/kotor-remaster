use ke_assets::{Assets, Handle, Texture};
use ke_frame::DrawList;
use ke_gpu::{Device, Format};
use ke_graph::{Contents, Frame, TextureId};
use ke_movie::Picture;

use crate::classic::Classic;
use crate::effects::Effects;
use crate::interface::Interface;
use crate::scene::Scene;
use crate::{RenderError, Shot};

/// Draws frames of a world. One serves the whole program.
#[derive(Debug)]
pub struct Renderer {
    scene: Scene,
    effects: Effects,
    classic: Classic,
    interface: Interface,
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
        Ok(Self {
            effects: Effects::new(device, assets.clone())?,
            scene: Scene::new(device, assets)?,
            classic: Classic::new(device, output)?,
            interface: Interface::new(device, output)?,
        })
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
        self.effects.update(&self.scene, shot);
        let tables = self.scene.send(frame, shot.seconds)?;
        self.classic.add(frame, &self.scene, tables, &mut self.effects, shot, output)
    }

    /// Adds the pass that draws what the screens want over `output`, or over one colour when there is nothing else.
    ///
    /// A picture in the list is a place in `pictures`. One that isn't loaded yet is left out.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw_interface<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        list: &DrawList,
        pictures: &[Handle<Texture>],
        output: TextureId<'f>,
        contents: Contents<[f32; 4]>,
    ) -> Result<(), RenderError> {
        self.scene.take_in_assets()?;
        self.interface.add(frame, self.scene.textures(), list, pictures, output, contents)
    }

    /// Adds the passes that fill `output` with a picture of a movie, as large as it fits, and black around it.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw_movie<'f>(
        &self,
        frame: &mut Frame<'f>,
        picture: &Picture,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        self.interface.add_movie(frame, picture, output)
    }

    /// Whether everything that the last frame should have shown is loaded, or known to be missing.
    pub fn is_complete(&self) -> bool {
        self.scene.is_complete()
    }
}
