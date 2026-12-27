use std::sync::Arc;
use std::time::Duration;

use ke_gpu::{Device, Format, Texture, TextureDesc, TextureUsage};
use ke_graph::{Capture, Contents, Extent, Graph};
use ke_jobs::{Background, Workers};
use ke_render::{Look, RemasterSettings, Renderer};

use crate::failure::Failure;
use crate::open_game::OpenGame;
use crate::screens::Seen;

/// Draws what the player sees.
#[derive(Debug)]
pub struct Painter {
    device: Device,
    graph: Graph,
    workers: Workers,
    /// How the pictures are stored that it draws into.
    format: Format,
    /// The renderer with what it has loaded of the open game.
    renderer: Option<(Arc<OpenGame>, Renderer)>,
    /// The look that was asked for last. It can have failed.
    look: Look,
}

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

impl Painter {
    pub fn new(device: &Device, format: Format) -> Result<Self, Failure> {
        Ok(Self {
            graph: Graph::new(device, Renderer::UPLOAD_BYTES)?,
            workers: Workers::for_this_machine()?,
            device: device.clone(),
            format,
            renderer: None,
            look: Look::Classic,
        })
    }

    /// Draws with a changed shader as soon as its file is saved, for whoever works on one.
    pub fn watch_shaders(&mut self, background: &Background) {
        self.graph.watch_shaders(background);
    }

    /// Whoever draws the open game.
    pub fn renderer(&self) -> Option<&Renderer> {
        self.renderer.as_ref().map(|(_, renderer)| renderer)
    }

    /// Whether everything that the last picture should have shown was there.
    pub fn is_complete(&self) -> bool {
        self.renderer.as_ref().is_some_and(|(_, renderer)| renderer.is_complete())
    }

    /// How long the graphics card has worked on the last picture that it has finished.
    pub fn drawing_time(&self) -> Duration {
        self.graph.times().iter().map(|pass| pass.start + pass.gpu).max().unwrap_or_default()
    }

    /// Lets the size of the next drawings go by how long the graphics card has needed for the last one.
    pub fn keep_pace(&mut self) {
        let time = self.drawing_time();
        if let Some((_, renderer)) = &mut self.renderer {
            renderer.learn_time(time);
        }
    }

    /// Draws into `image`. On demand it also hands out a copy of the picture.
    pub fn paint(
        &mut self,
        seen: &Seen,
        remaster: &RemasterSettings,
        image: &Texture,
        wants_copy: bool,
    ) -> Result<Option<Capture>, Failure> {
        self.follow(seen.game)?;
        self.change_look(seen.graphics.remaster);
        if let Some((game, renderer)) = &mut self.renderer {
            renderer.set_graphics(seen.graphics, game.game())?;
            renderer.remaster_settings_mut().clone_from(remaster);
        }
        let display = Extent::new(image.width(), image.height());
        let size = self.renderer().map_or(display.into(), |renderer| renderer.frame_size(display));
        let mut frame = self.graph.begin(size)?;
        let display = frame.output(image);
        let output = self.renderer.as_ref().map_or(display, |(_, renderer)| renderer.canvas(&mut frame, display));
        match (&mut self.renderer, seen.movie) {
            (Some((_, renderer)), Some(picture)) => renderer.draw_movie(&mut frame, picture, output)?,
            (Some((_, renderer)), None) => {
                let mut below = Contents::Clear(BLACK);
                if let Some(shot) = &seen.world {
                    renderer.draw(&mut frame, shot, output)?;
                    below = Contents::Keep;
                }
                renderer.draw_interface(&mut frame, seen.list, &seen.pictures, output, below)?;
            }
            (None, _) => {
                let mut pass = frame.pass("nothing yet");
                pass.color(output, Contents::Clear(BLACK));
                pass.record(|_| ());
            }
        }
        if let Some((_, renderer)) = &self.renderer {
            renderer.show(&mut frame, output, display);
        }
        let output = display;
        let copy = if wants_copy { Some(frame.capture(output)?) } else { None };
        frame.run(&self.workers)?;
        Ok(copy)
    }

    /// Draws the world alone, without the screens over it, and hands out a copy. `None` without a world.
    pub fn photograph(&mut self, seen: &Seen, [width, height]: [u32; 2]) -> Result<Option<Capture>, Failure> {
        let (Some((_, renderer)), Some(shot)) = (&mut self.renderer, &seen.world) else { return Ok(None) };
        let image = self.device.create_texture(&TextureDesc {
            name: "photo",
            format: self.format,
            width,
            height,
            clear: BLACK,
            usage: TextureUsage::RENDER_TARGET,
            ..Default::default()
        })?;
        let mut frame = self.graph.begin(renderer.frame_size(Extent::new(width, height)))?;
        let output = frame.output(&image);
        renderer.draw(&mut frame, shot, output)?;
        let copy = frame.capture(output)?;
        frame.run(&self.workers)?;
        Ok(Some(copy))
    }

    /// Gets a new renderer when another game was opened.
    fn follow(&mut self, game: Option<&Arc<OpenGame>>) -> Result<(), Failure> {
        let is_same = match (&self.renderer, game) {
            (Some((drawn, _)), Some(open)) => Arc::ptr_eq(drawn, open),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            // Two games together may be more than the graphics card can hold.
            self.renderer = None;
            if let Some(game) = game {
                let mut renderer = Renderer::new(&self.device, game.assets.clone(), self.format)?;
                if let Some(own) = &game.own {
                    renderer.set_surfaces(own.surfaces.clone());
                    renderer.set_fsr(own.fsr());
                }
                (self.renderer, self.look) = (Some((game.clone(), renderer)), Look::Classic);
                self.save_pipelines();
            }
        }
        Ok(())
    }

    /// Draws in the look that the player has chosen from now on. When that fails, the game goes on in the one before.
    fn change_look(&mut self, is_remaster: bool) {
        let Some((game, renderer)) = &mut self.renderer else { return };
        let look = if is_remaster && game.own.is_some() { Look::Remaster } else { Look::Classic };
        if self.look == look {
            return;
        }
        self.look = look;
        match renderer.set_look(look) {
            Ok(()) => self.save_pipelines(),
            Err(error) => ke_log::error!("the look stays as it is: {error}"),
        }
    }

    fn save_pipelines(&self) {
        if let Err(error) = self.device.save_pipelines() {
            ke_log::warn!("the pipelines of the graphics driver aren't kept: {error}");
        }
    }
}
