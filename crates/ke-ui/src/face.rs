use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::text::Text;
use crate::{Border, Extent, Image, Pulse, color};

/// Which of the simple controls something is. They differ in which frame and color they show when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FaceKind {
    /// Always the same.
    Label,
    /// Shows another frame when it is lit.
    LabelHilight,
    /// Shows another frame when it is lit, and a pulsing text in another color.
    Button,
    /// A button that is on or off.
    Toggle,
    /// A toggle of the options: a ring with its text beside it, in the colors of the interface.
    Check,
}

impl FaceKind {
    /// Whether it can be on.
    pub(crate) fn is_toggle(self) -> bool {
        matches!(self, Self::Toggle | Self::Check)
    }
}

/// The look of a label, a button or a row: a frame for each state, and a text.
#[derive(Clone, Debug)]
pub(crate) struct Face {
    pub kind: FaceKind,
    pub plain: Border,
    pub lit: Border,
    pub on: Border,
    pub lit_on: Border,
    pub text: Text,
}

/// What a [`Face`] looks like at the moment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FaceState {
    pub lit: bool,
    pub on: bool,
    pub disabled: bool,
    /// Instead of the color of the text.
    pub color: Option<Vec3>,
    /// Instead of the filling.
    pub fill: Option<Option<Image>>,
    /// Instead of the color of the frame and the filling.
    pub fill_color: Option<Vec3>,
    pub alpha: f32,
}

impl Face {
    /// The box of its text (K1 0x00417780, 0x004178e0, 0x00417a20). The text of a toggle has all of it (0x00417ba0).
    pub(crate) fn text_place(&self, place: Extent) -> Extent {
        match self.kind {
            FaceKind::Label => self.plain.inner(place),
            FaceKind::LabelHilight | FaceKind::Button => self.plain.inner(place).intersection(self.lit.inner(place)),
            FaceKind::Toggle => place,
            FaceKind::Check => Extent { left: place.left + 30, width: place.width - 30, ..place },
        }
    }

    /// Where its frame and filling go. The ring of a check box is 25 wide and tall (K1 0x006de000).
    fn frame_place(&self, place: Extent) -> Extent {
        if self.kind != FaceKind::Check {
            return place;
        }
        Extent { left: place.left, top: place.top + (place.height - 25) / 2 + 2, width: 25, height: 25 }
    }

    /// How tall the original makes it for `text` when it is `place.width` wide. It forgets the frame of a label (K1
    /// 0x006ddc80), but not that of a button (0x0067bc40).
    pub(crate) fn height_of(&self, text: &mut Text, place: Extent) -> i32 {
        let frame = if self.kind == FaceKind::Label { 0 } else { 2 * self.plain.dimension };
        text.height(self.text_place(place).width) + frame
    }

    /// Draws it with a text (K1 0x00417750, 0x00417880, 0x00417ab0, 0x00417b10).
    pub(crate) fn draw(&self, text: &mut Text, state: &FaceState, canvas: &mut Canvas, place: Extent, pulse: &Pulse) {
        let border = match (self.kind, state.lit, state.on) {
            (FaceKind::Label, ..) | (_, false, false) => &self.plain,
            (FaceKind::Toggle | FaceKind::Check, true, true) => &self.lit_on,
            (FaceKind::Toggle | FaceKind::Check, false, true) => &self.on,
            (_, true, _) => &self.lit,
            (_, false, true) => &self.plain,
        };
        let frame_place = self.frame_place(place);
        // K1 0x006de160.
        let own_color = if state.lit { color::LIT } else { color::PLAIN };
        let frame_color = state.fill_color.or((self.kind == FaceKind::Check).then_some(own_color));
        if state.fill.is_some() || frame_color.is_some() {
            let mut border = border.clone();
            border.fill = state.fill.unwrap_or(border.fill);
            border.color = frame_color.unwrap_or(border.color);
            border.draw(canvas, frame_place, state.alpha, pulse);
        } else {
            border.draw(canvas, frame_place, state.alpha, pulse);
        }
        // K1 0x00418e00 gives a lit button its color and lets its text pulse, 0x00418db0 takes both from a disabled one.
        let is_button = matches!(self.kind, FaceKind::Button | FaceKind::Toggle | FaceKind::Check);
        let glows = state.lit && !state.disabled && is_button;
        let color = match state.color {
            _ if state.disabled => color::DISABLED,
            Some(color) => color,
            None if glows => color::LIT,
            None if self.kind == FaceKind::Check => color::PLAIN,
            None => text.color,
        };
        let alpha = if glows { pulse.lit * state.alpha } else { state.alpha };
        let place = self.text_place(place);
        text.draw(canvas, place, color, alpha, pulse);
    }
}
