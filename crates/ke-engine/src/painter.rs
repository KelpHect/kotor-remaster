use std::sync::Arc;

use ke_gpu::{Device, Format, Texture};
use ke_graph::{Capture, Contents, Extent, Graph};
use ke_jobs::Workers;
use ke_render::Renderer;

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
        })
    }

    /// Draws into `image`. On demand it also hands out a copy of the picture.
    pub fn paint(&mut self, seen: &Seen, image: &Texture, wants_copy: bool) -> Result<Option<Capture>, Failure> {
        self.follow(seen.game)?;
        let mut frame = self.graph.begin(Extent::new(image.width(), image.height()))?;
        let output = frame.output(image);
        match (&mut self.renderer, seen.movie) {
            (Some((_, renderer)), Some(picture)) => renderer.draw_movie(&mut frame, picture, output)?,
            (Some((_, renderer)), None) => {
                renderer.draw_interface(&mut frame, seen.list, &seen.pictures, output, Contents::Clear(BLACK))?;
            }
            (None, _) => {
                let mut pass = frame.pass("nothing yet");
                pass.color(output, Contents::Clear(BLACK));
                pass.record(|_| ());
            }
        }
        let copy = if wants_copy { Some(frame.capture(output)?) } else { None };
        frame.run(&self.workers)?;
        Ok(copy)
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
                let renderer = Renderer::new(&self.device, game.assets.clone(), self.format)?;
                self.renderer = Some((game.clone(), renderer));
                if let Err(error) = self.device.save_pipelines() {
                    ke_log::warn!("the pipelines of the graphics driver aren't kept: {error}");
                }
            }
        }
        Ok(())
    }
}
