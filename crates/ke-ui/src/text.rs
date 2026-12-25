use std::sync::Arc;

use ke_frame::Rect;
use ke_math::{Vec2, Vec3};

use crate::canvas::Canvas;
use crate::font::Line;
use crate::{Extent, Font, Pulse};

/// Where a text lies in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alignment {
    /// From left to right.
    pub across: Across,
    /// From top to bottom.
    pub down: Down,
}

/// Where the lines of a text lie from left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Across {
    #[default]
    Left,
    Center,
    Right,
}

/// Where a text lies from top to bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Down {
    #[default]
    Top,
    Center,
    Bottom,
}

impl Alignment {
    /// In the middle of its box.
    pub const CENTER: Self = Self { across: Across::Center, down: Down::Center };

    /// From the number in a layout.
    pub(crate) fn from_bits(bits: i32) -> Self {
        let across = match bits & 7 {
            2 => Across::Center,
            4 => Across::Right,
            _ => Across::Left,
        };
        let down = match bits & 0x38 {
            0x10 => Down::Center,
            0x20 => Down::Bottom,
            _ => Down::Top,
        };
        Self { across, down }
    }
}

/// A text in a box, broken into lines.
#[derive(Clone, Debug, Default)]
pub(crate) struct Text {
    pub font: Option<Arc<Font>>,
    pub color: Vec3,
    pub alignment: Alignment,
    pub pulses: bool,
    content: String,
    letters: Vec<u8>,
    lines: Vec<Line>,
    /// The width the lines are for.
    width: Option<i32>,
}

/// The original reads every letter this far to the left and above of where it is in the picture (K1 0x0045a850).
const SHIFT: f32 = 0.0001;

impl Text {
    /// An empty text in a look.
    pub(crate) fn new(font: Option<Arc<Font>>, color: Vec3, alignment: Alignment, pulses: bool) -> Self {
        Self { font, color, alignment, pulses, ..Self::default() }
    }

    pub(crate) fn set(&mut self, content: &str) {
        if self.content != content {
            self.content.clear();
            self.content.push_str(content);
            self.letters = self.font.as_ref().map(|font| font.encode(content)).unwrap_or_default();
            self.width = None;
        }
    }

    /// Breaks the text into lines for a box of this width.
    fn wrap(&mut self, width: i32) {
        if self.width != Some(width) {
            self.lines = self.font.as_ref().map(|font| font.wrap(&self.letters, width)).unwrap_or_default();
            self.width = Some(width);
        }
    }

    /// How tall it is in a box of this width. An empty text is as tall as one line, which is how the original sizes the
    /// rows of a list (such as K1 0x006ddc80).
    pub(crate) fn height(&mut self, width: i32) -> i32 {
        self.wrap(width);
        match &self.font {
            Some(font) if self.letters.is_empty() => font.line_height(),
            Some(font) => font.text_height(self.lines.len()),
            None => 0,
        }
    }

    /// Draws it into the box `place` (K1 0x0045a850).
    ///
    /// A text that is too tall is not cut off evenly: in the middle or at the bottom of its box it loses its first lines
    /// until the rest begins inside. Lines that begin inside are drawn whole, even past the bottom of the box.
    pub(crate) fn draw(&mut self, canvas: &mut Canvas, place: Extent, color: Vec3, alpha: f32, pulse: &Pulse) {
        if place.width == 0 || place.height == 0 {
            return;
        }
        self.wrap(place.width);
        let Some(font) = &self.font else { return };
        let alpha = if self.pulses { pulse.lit } else { alpha };
        let [view_width, view_height] = canvas.size().map(f64::from);
        let (scale, letter_height) = (font.scale(), font.letter_height());
        // The spaces are divided by the size of the view on their way, so they all but vanish.
        let [space_right, space_below] = font.spacing();
        let pitch = |code: Option<&u8>| {
            let (upper_left, lower_right) = font.cell(code.copied().unwrap_or(0));
            (space_below / view_height + f64::from(upper_left.y) - f64::from(lower_right.y)) * scale
        };

        let box_height = f64::from(place.height);
        let mut height = letter_height * self.lines.len() as f64;
        let mut hidden = 0;
        let mut top = f64::from(place.top);
        match self.alignment.down {
            Down::Top => {}
            Down::Center => {
                let mut above = (box_height - height) / 2.0;
                while above < 0.0 && hidden < self.lines.len() {
                    above += letter_height;
                    hidden += 1;
                }
                top += above;
            }
            Down::Bottom => {
                while height > box_height && hidden < self.lines.len() {
                    height -= letter_height;
                    hidden += 1;
                }
                top += box_height - height;
            }
        }

        for (number, line) in self.lines.iter().enumerate().skip(hidden) {
            let next = self.lines.get(number + 1).map_or(self.letters.len(), |line| line.start);
            let above_view = top + pitch(self.letters.get(line.start)) < 0.0;
            if line.count > 0 && !above_view {
                if f64::from(place.top + place.height) < top {
                    break;
                }
                let free = f64::from(place.width - line.width);
                let mut left = f64::from(place.left)
                    + match self.alignment.across {
                        Across::Left => 0.0,
                        Across::Center => free / 2.0,
                        Across::Right => free,
                    };
                let hyphen = line.hyphen.then_some(&b'-');
                for code in self.letters[line.start..line.start + line.count].iter().chain(hyphen) {
                    let (upper_left, lower_right) = font.cell(*code);
                    let width = (f64::from(lower_right.x) - f64::from(upper_left.x)) * scale;
                    // The first 32 are little pictures with colors of their own.
                    let color = if *code < b' ' { Vec3::ONE } else { color };
                    let uv = Rect::new(
                        Vec2::new(upper_left.x - SHIFT, 1.0 - (upper_left.y - SHIFT)),
                        Vec2::new(lower_right.x - SHIFT, 1.0 - (lower_right.y - SHIFT)),
                    );
                    if width > 0.0 {
                        let min = canvas.pixel([left as f32, top as f32]);
                        let size = canvas.scale() * Vec2::new(width as f32, letter_height as f32);
                        canvas.letter(&font.image, Rect::new(min, min + size), uv, color, alpha);
                    }
                    left += width + space_right / view_width * scale;
                }
            }
            top += pitch(self.letters.get(if line.count == 0 { line.start } else { next }));
            if top > view_height {
                break;
            }
        }
    }
}
