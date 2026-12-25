use crate::canvas::Canvas;
use crate::color::{self, Color};
use crate::text::Text;
use crate::{Border, Extent, Image, Pulse};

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
    /// Whether it stays as it is when it is lit, under the frame and the filling for that.
    pub glows: bool,
    /// Whether its text keeps its color while it can't be used.
    pub stays_bright: bool,
    pub text: Text,
    /// Whether the text has a black line around it.
    pub is_outlined: bool,
}

/// Where the black copies of a text lie that make a line around it, seen from the text (K1 0x006aeac0).
const OUTLINE: [[i32; 2]; 4] = [[-1, 1], [1, 1], [1, -1], [-1, -1]];

/// Other colors for a frame, and for what it is filled with, than the layout has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The color while the control isn't lit.
    pub plain: Color,
    /// How strong it is then, from 0 to 1.
    pub strength: f32,
    /// The color while it is lit. The frame pulses then.
    pub lit: Color,
}

/// What a [`Face`] looks like at the moment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FaceState {
    pub lit: bool,
    pub on: bool,
    pub disabled: bool,
    /// Whether the filling brightens and dims while it isn't lit.
    pub pulses: bool,
    /// Whether the frame does so.
    pub frame_pulses: bool,
    /// Instead of the color of the text.
    pub color: Option<Color>,
    /// Whether the text looks as if it were that of a button that is lit.
    pub is_marked: bool,
    /// Instead of the filling.
    pub fill: Option<Option<Image>>,
    /// Instead of the colors of the frame.
    pub frame: Option<Frame>,
    /// Instead of the color of the frame while it isn't lit.
    pub tint: Option<Color>,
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
    /// 0x006ddc80), but not that of a button (0x0067bc40) or the one that a lit label gets (0x00626920).
    pub(crate) fn height_of(&self, text: &mut Text, place: Extent) -> i32 {
        let frame = match self.kind {
            FaceKind::Label => 0,
            FaceKind::LabelHilight => 2 * self.lit.dimension,
            FaceKind::Button | FaceKind::Toggle | FaceKind::Check => 2 * self.plain.dimension,
        };
        text.height(self.text_place(place).width) + frame
    }

    /// Draws it with a text (K1 0x00417750, 0x00417880, 0x00417ab0, 0x00417b10).
    pub(crate) fn draw(&self, text: &mut Text, state: &FaceState, canvas: &mut Canvas, place: Extent, pulse: &Pulse) {
        // K1 0x00418db0.
        let is_button = matches!(self.kind, FaceKind::Button | FaceKind::Toggle | FaceKind::Check);
        let state = &FaceState { lit: state.lit && !(state.disabled && is_button), ..*state };
        let border = match (self.kind, state.lit, state.on) {
            (FaceKind::Label, ..) | (_, false, false) => &self.plain,
            (FaceKind::Toggle | FaceKind::Check, true, true) => &self.lit_on,
            (FaceKind::Toggle | FaceKind::Check, false, true) => &self.on,
            (_, true, _) => &self.lit,
            (_, false, true) => &self.plain,
        };
        let frame_place = self.frame_place(place);
        if self.glows && state.lit {
            self.draw(&mut Text::default(), &FaceState { lit: false, ..*state }, canvas, place, pulse);
        }
        let state = if self.glows && state.lit { &FaceState { fill: None, frame: None, ..*state } } else { state };
        let mut border = border.clone();
        let mut alpha = state.alpha;
        border.fill = state.fill.unwrap_or(border.fill);
        border.fill_pulses |= state.pulses && !state.lit;
        border.frame_pulses |= state.frame_pulses;
        if let Some(frame) = state.frame {
            if state.lit {
                (border.color, border.frame_pulses) = (frame.lit, true);
            } else {
                border.color = frame.plain;
                alpha *= frame.strength;
            }
        } else if self.kind == FaceKind::Check {
            // K1 0x006de160.
            border.color = if state.lit { color::LIT } else { color::PLAIN };
        } else if let Some(tint) = state.tint.filter(|_| !state.lit) {
            border.color = tint;
        } else if state.disabled && is_button {
            border.color.1 = color::DISABLED.1;
        }
        border.draw(canvas, frame_place, alpha, pulse);
        // K1 0x00418e00 gives a lit button its color and lets its text pulse.
        let glows = state.is_marked || state.lit && is_button;
        let color = match state.color {
            Some(color) => color,
            None if state.disabled && !self.stays_bright => color::OFF,
            None if glows => color::LIT,
            None if self.kind == FaceKind::Check => color::PLAIN,
            None => text.color,
        };
        let alpha = if glows { pulse.lit * state.alpha } else { state.alpha };
        let place = self.text_place(place);
        if self.is_outlined {
            for way in OUTLINE {
                text.draw(canvas, place.moved(way), color::BLACK, alpha, pulse);
            }
        }
        text.draw(canvas, place, color, alpha, pulse);
    }
}
