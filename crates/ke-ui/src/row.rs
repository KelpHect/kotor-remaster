use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::face::{Face, FaceState};
use crate::text::Text;
use crate::{Extent, Pulse};

/// A row of a list, in the look that the layout gives its rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The text.
    pub text: String,
    /// Its color, when it isn't the layout's.
    pub color: Option<Vec3>,
    /// Makes the row as tall as its text. Otherwise it has the height from the layout.
    pub fits_text: bool,
    /// Whether it is on, in a list of toggles.
    pub on: bool,
}

/// The parts of a row that are worked out once.
#[derive(Clone, Debug, Default)]
pub(crate) struct RowState {
    text: Text,
}

impl Row {
    /// A row with a text, as tall as the layout says.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// A row that is as tall as its text.
    pub fn fitting(text: impl Into<String>) -> Self {
        Self { text: text.into(), fits_text: true, ..Self::default() }
    }

    pub(crate) fn state(&self, face: &Face) -> RowState {
        let mut text = face.text.clone();
        text.set(&self.text);
        RowState { text }
    }

    pub(crate) fn height(&self, state: &mut RowState, face: &Face, place: Extent) -> i32 {
        if self.fits_text { face.height_of(&mut state.text, place) } else { place.height }
    }

    pub(crate) fn draw(
        &self,
        state: &mut RowState,
        face: &Face,
        lit: bool,
        canvas: &mut Canvas,
        place: Extent,
        pulse: &Pulse,
    ) {
        let look = FaceState { lit, on: self.on, color: self.color, alpha: 1.0, ..FaceState::default() };
        face.draw(&mut state.text, &look, canvas, place, pulse);
    }
}
