use ke_formats::Game;
use ke_frame::DrawList;
use ke_math::Vec2;

use crate::canvas::Canvas;
use crate::fit::{Fit, ORIGINAL_SIZES};
use crate::source::Library;
use crate::{Extent, color};

/// Draws the art around a page, over the whole display (K1 0x0040ae80).
///
/// The games have a picture for each of the original's sizes, named like `1024x768back`, with the surround of a page
/// painted in its middle. A display of another size gets the smallest one that covers it, as large as the page beside it,
/// so that the painted surround still fits. Where a display is wider than all of them, they go on as in a mirror.
///
/// The pages of K2 have their surround in their own layouts, and nothing but black behind them.
pub(crate) fn draw_backdrop(list: &mut DrawList, library: &mut Library, fit: &Fit, kind: &str) {
    if fit.game == Game::K2 {
        return Canvas::new(list, fit, Vec2::ZERO, fit.scale).fill(color::BLACK, 1.0);
    }
    let size = fit.size.map(|side| side as f32 / fit.scale);
    let is_covered = |art: &&[u32; 2]| art[0] as f32 >= size[0] && art[1] as f32 >= size[1];
    // The smallest size has no picture of its own (K1 0x0040a3e0).
    let sizes = &ORIGINAL_SIZES[1..];
    let art = *sizes.iter().find(is_covered).unwrap_or(&[1600, 1200]);
    let Some(image) = library.image(&format!("{}x{}{kind}", art[0], art[1])) else { return };
    let art = if fit.size == ORIGINAL_SIZES[0] { fit.size } else { art };
    let place = Extent::new(0, 0, art[0] as i32, art[1] as i32);
    let free =
        (Vec2::new(fit.size[0] as f32, fit.size[1] as f32) - Vec2::new(art[0] as f32, art[1] as f32) * fit.scale) / 2.0;
    let mut canvas = Canvas::new(list, fit, Vec2::new(free.x.floor(), free.y.floor()), fit.scale);
    canvas.image(&image, place, Default::default(), color::WHITE, 1.0);
    if free.x > 0.0 {
        for side in [-place.width, place.width] {
            canvas.mirrored(&image, place.moved([side, 0]));
        }
    }
}
