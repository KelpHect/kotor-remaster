use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::face::{Face, FaceKind, FaceState};
use crate::text::Text;
use crate::{Border, Extent, Pulse, color};

/// A row of a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The text.
    pub text: String,
    /// Its color, when it isn't the layout's.
    pub color: Option<Vec3>,
    /// How tall the row is.
    pub height: RowHeight,
    /// Whether it is on, in a list of things that can be.
    pub on: bool,
    /// What it looks like.
    pub look: RowLook,
}

/// How tall a [`Row`] is. All rows of a list become as tall as the tallest, and a little more to fill the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowHeight {
    /// As in the layout.
    #[default]
    Layout,
    /// As tall as its text.
    Text,
    /// This tall.
    Fixed(i32),
}

/// What a [`Row`] looks like.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RowLook {
    /// As in the layout.
    #[default]
    Layout,
    /// With a frame in the colors of the interface, which pulses when the row is lit (K1 0x006cc680, 0x006dd910).
    Framed,
    /// A check box of the options.
    Check,
    /// An action, and the key for it in a box of its own (K1 0x006ec250).
    Key {
        /// The name of the key.
        key: String,
        /// The color of both frames.
        color: Vec3,
        /// Whether the box waits for a new key.
        is_waiting: bool,
    },
}

/// The parts of a row that are worked out once.
#[derive(Clone, Debug, Default)]
pub(crate) struct RowState {
    text: Text,
    /// The text of the second box.
    key: Text,
}

/// The width of the box for a key, and how much of the row it takes with the gap before it.
const KEY_WIDTH: i32 = 195;
const KEY_ROOM: i32 = 197;

impl Row {
    /// A row with a text.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// A row that is as tall as its text.
    pub fn fitting(text: impl Into<String>) -> Self {
        Self { height: RowHeight::Text, ..Self::new(text) }
    }

    /// In a look.
    pub fn looking(self, look: RowLook) -> Self {
        Self { look, ..self }
    }

    pub(crate) fn state(&self, face: &Face) -> RowState {
        let with = |content: &str| {
            let mut text = face.text.clone();
            text.set(content);
            text
        };
        let key = if let RowLook::Key { key, .. } = &self.look { with(key) } else { Text::default() };
        RowState { text: with(&self.text), key }
    }

    pub(crate) fn height(&self, state: &mut RowState, face: &Face, place: Extent) -> i32 {
        match (self.height, &self.look) {
            (RowHeight::Layout, _) => place.height,
            (RowHeight::Fixed(height), _) => height,
            // K1 0x006ed610.
            (RowHeight::Text, RowLook::Key { .. }) => {
                let place = Extent { width: place.width - KEY_ROOM, ..place };
                2 * (face.plain.dimension.max(face.lit.dimension) + state.text.height(face.plain.inner(place).width))
            }
            (RowHeight::Text, _) => face.height_of(&mut state.text, place),
        }
    }

    pub(crate) fn draw(
        &self,
        state: &mut RowState,
        face: &Face,
        is_lit: bool,
        canvas: &mut Canvas,
        place: Extent,
        pulse: &Pulse,
    ) {
        let look = FaceState { lit: is_lit, on: self.on, color: self.color, alpha: 1.0, ..FaceState::default() };
        let with_color = |border: &Border, color| Border { color, ..border.clone() };
        match &self.look {
            RowLook::Layout => face.draw(&mut state.text, &look, canvas, place, pulse),
            RowLook::Framed => {
                let lit = Border { frame_pulses: true, ..with_color(&face.lit, color::LIT) };
                let face = Face { plain: with_color(&face.plain, color::PLAIN), lit, ..face.clone() };
                face.draw(&mut state.text, &look, canvas, place, pulse);
            }
            RowLook::Check => {
                let face = Face { kind: FaceKind::Check, ..face.clone() };
                face.draw(&mut state.text, &look, canvas, place, pulse);
            }
            RowLook::Key { color, is_waiting, .. } => {
                let mut face = Face { plain: with_color(&face.plain, *color), ..face.clone() };
                let name_place = Extent { width: place.width - KEY_ROOM, ..place };
                face.draw(&mut state.text, &look, canvas, name_place, pulse);
                if *is_waiting {
                    face.plain.color = color::LIT;
                    (face.plain.frame_pulses, face.plain.fill_pulses) = (true, true);
                }
                let left = place.left + name_place.width + KEY_ROOM - KEY_WIDTH;
                let key_place = Extent { left, width: KEY_WIDTH, ..place };
                face.draw(&mut state.key, &FaceState { lit: false, ..look }, canvas, key_place, pulse);
            }
        }
    }
}
