//! The interface: what the screens draw over the picture, and movies.
//!
//! It is drawn at the size of the display. Colours are mixed as they are stored, because the original does the same.

mod movies;
mod quads;

use ke_assets::{Arrangement, Handle, Texture as Asset};
use ke_frame::{DrawItem, DrawList, Quad, Rect, StageView};
use ke_gpu::{Device, Format, ViewIndex};
use ke_graph::{Contents, Extent, Frame, TextureId};
use ke_math::Vec2;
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

/// Where the pictures in a list come from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pictures<'a, 'f> {
    /// The textures for the numbers in the list.
    pub(crate) textures: &'a [Handle<Asset>],
    /// Those that are loaded.
    pub(crate) loaded: &'a Textures,
    /// What was drawn of every stage in the list, if anything.
    pub(crate) stages: &'a [Option<TextureId<'f>>],
}

impl Interface {
    pub(crate) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self { quads: Quads::new(device, output)?, movies: Movies::new(device, output)? })
    }

    /// Draws a list in its order.
    ///
    /// What names a texture that isn't loaded, or one that isn't a single picture, is left out.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        list: &DrawList,
        pictures: &Pictures<'_, 'f>,
        output: TextureId<'f>,
        contents: Contents<[f32; 4]>,
    ) -> Result<(), RenderError> {
        let quad_row = |quad: &Quad| {
            let picture = match quad.image {
                Some(id) => {
                    let texture = pictures.loaded.get(*pictures.textures.get(id.0 as usize)?)?;
                    (texture.asset.arrangement == Arrangement::Single).then_some(texture.view)
                }
                None => Some(ViewIndex::NONE),
            };
            Some(self.quads.row(quad, picture?))
        };
        let mut rows: Vec<QuadRow> = Vec::with_capacity(list.items.len());
        let mut shown = Vec::new();
        let mut stages = pictures.stages.iter();
        for item in &list.items {
            match item {
                DrawItem::Quad(quad) => rows.extend(quad_row(quad)),
                DrawItem::Stage(view) => {
                    let Some(Some(picture)) = stages.next() else { continue };
                    shown.push((rows.len(), *picture));
                    rows.push(Quads::stage(&place_of(view).0, &view.clip));
                }
            }
        }
        self.quads.add(frame, &rows, &shown, output, contents)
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

/// The pixels that a stage covers, and how many they are.
pub(crate) fn place_of(view: &StageView) -> (Rect, Extent) {
    let round = |at: Vec2| Vec2::new(at.x.round(), at.y.round());
    let (min, max) = (round(view.place.min), round(view.place.max));
    let size = (max - min).max(Vec2::ONE);
    (Rect::new(min, min + size), Extent { width: size.x as u32, height: size.y as u32 })
}
