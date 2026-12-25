//! The interface: what the screens draw over the picture, and movies.
//!
//! It is drawn at the size of the display. Colours are mixed as they are stored, because the original does the same.

mod movies;
mod quads;

use ke_assets::{Arrangement, Handle, Texture as Asset};
use ke_frame::{DrawItem, DrawList};
use ke_gpu::{Device, Format, ViewIndex};
use ke_graph::{Contents, Frame, TextureId};
use ke_movie::Picture;

use crate::RenderError;
use crate::scene::Textures;
use movies::Movies;
use quads::{QuadRow, Quads};

/// The passes of the interface.
#[derive(Debug)]
pub(crate) struct Interface {
    quads: Quads,
    movies: Movies,
}

impl Interface {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self { quads: Quads::new(device, output)?, movies: Movies::new(device, output)? })
    }

    /// Draws a list in its order. `pictures` has the textures for its numbers.
    ///
    /// What names a texture that isn't loaded, or one that isn't a single picture, is left out.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        textures: &Textures,
        list: &DrawList,
        pictures: &[Handle<Asset>],
        output: TextureId<'f>,
        contents: Contents<[f32; 4]>,
    ) -> Result<(), RenderError> {
        let row = |item: &DrawItem| {
            let DrawItem::Quad(quad) = item else { return None };
            let picture = match quad.image {
                Some(id) => {
                    let texture = textures.get(*pictures.get(id.0 as usize)?)?;
                    (texture.asset.arrangement == Arrangement::Single).then_some(texture.view)
                }
                None => Some(ViewIndex::NONE),
            };
            Some(self.quads.row(quad, picture?))
        };
        let rows: Vec<QuadRow> = list.items.iter().filter_map(row).collect();
        self.quads.add(frame, &rows, output, contents)
    }

    /// Fills `output` with a picture of a movie.
    pub(crate) fn add_movie<'f>(
        &self,
        frame: &mut Frame<'f>,
        picture: &Picture,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        self.movies.add(frame, picture, output)
    }
}
