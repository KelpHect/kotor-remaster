use std::collections::HashMap;

use ke_formats::{CodePage, Font as Metrics};
use ke_math::Vec2;

use crate::Image;

/// A font of the games: a picture of all letters and where each one is.
#[derive(Clone, Debug)]
pub struct Font {
    /// The picture.
    pub(crate) image: Image,
    metrics: Metrics,
    /// The number of a letter in the picture.
    codes: HashMap<char, u8>,
}

/// A line of a wrapped text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    /// The first letter.
    pub start: usize,
    /// How many letters.
    pub count: usize,
    /// How wide the original believes it is. It drops fractions letter by letter, and texts are centred with the result.
    pub width: i32,
    /// Whether a word is cut here and gets a hyphen.
    pub hyphen: bool,
}

/// Shown for letters that the font doesn't have.
const UNKNOWN: u8 = b'?';

impl Font {
    /// A font whose letters are numbered as in `page`.
    pub fn new(image: Image, metrics: Metrics, page: CodePage) -> Self {
        let codes = (0..=u8::MAX).flat_map(|code| page.decode(&[code]).chars().map(move |c| (c, code)).next());
        Self { image, metrics, codes: codes.collect() }
    }

    /// The numbers of the letters of a text.
    pub(crate) fn encode(&self, text: &str) -> Vec<u8> {
        text.chars().filter(|c| *c != '\r').map(|c| self.codes.get(&c).copied().unwrap_or(UNKNOWN)).collect()
    }

    /// The corners of a letter in the picture. A number past the end has no size.
    pub(crate) fn cell(&self, code: u8) -> (Vec2, Vec2) {
        let index = usize::from(code);
        let corner = |corners: &[Vec2]| corners.get(index).copied().unwrap_or_default();
        (corner(&self.metrics.upper_left), corner(&self.metrics.lower_right))
    }

    /// How many pixels a distance in the picture is.
    pub(crate) fn scale(&self) -> f64 {
        f64::from(self.metrics.texture_width) * 100.0
    }

    /// How tall letters are drawn, in pixels. The original rounds it to 32 bits, so that 0.16 makes 16 and not a little
    /// more, which would not fit a box of 16.
    pub(crate) fn letter_height(&self) -> f64 {
        f64::from((f64::from(self.metrics.height) * 100.0) as f32)
    }

    /// The space between letters and between lines, in pixels.
    pub(crate) fn spacing(&self) -> [f64; 2] {
        [self.metrics.spacing_right, self.metrics.spacing_bottom].map(|space| f64::from(space) * 100.0)
    }

    /// The width of a letter in the picture as the original computes it, in hundredths of a pixel.
    fn letter_width(&self, code: u8) -> f64 {
        let (upper_left, lower_right) = self.cell(code);
        (f64::from(lower_right.x) - f64::from(upper_left.x)) * f64::from(self.metrics.texture_width)
    }

    /// The width of a letter with the space after it.
    fn advance(&self, code: u8) -> f64 {
        (self.letter_width(code) + f64::from(self.metrics.spacing_right)) * 100.0
    }

    /// The height of a text of so many lines (K1 0x00414eb0, 0x0045b7a0). Fonts under 16 pixels get one pixel more.
    pub(crate) fn text_height(&self, lines: usize) -> i32 {
        let line = f64::from(self.metrics.spacing_bottom) + f64::from(self.metrics.height);
        (line * 100.0 * lines as f64 + 0.5) as i32 + self.extra_height()
    }

    /// The height of an empty text (K1 0x00414ee0).
    pub(crate) fn line_height(&self) -> i32 {
        self.pixel_height() + self.extra_height()
    }

    /// K1 0x00459610.
    fn pixel_height(&self) -> i32 {
        (self.letter_height() + 0.5) as i32
    }

    fn extra_height(&self) -> i32 {
        i32::from(self.pixel_height() < 16)
    }

    /// Breaks a text into lines, step by step like the original (K1 0x0045a2f0), so that every line ends where it does
    /// there.
    ///
    /// A line ends at the last space, or after the last hyphen between two letters, before the letter that reaches `limit`.
    /// A word that is longer than a line is cut and gets a hyphen. A text of one or two letters in a very narrow box has
    /// no lines at all.
    pub(crate) fn wrap(&self, text: &[u8], limit: i32) -> Vec<Line> {
        // The original computes with 16 bits here.
        let limit = i32::from(limit as i16);
        let mut lines = Vec::new();
        let at = |place: usize| text.get(place).copied().unwrap_or(0);
        let first = |place: usize| (self.letter_width(at(place)) * 100.0) as i32;
        let o_width = {
            let (upper_left, lower_right) = self.cell(b'o');
            let width = f64::from(lower_right.x) + f64::from(self.metrics.spacing_right) - f64::from(upper_left.x);
            (width * f64::from(self.metrics.texture_width) * 100.0) as i32
        };
        if text.len() <= 2 && limit < 2 * o_width {
            return lines;
        }
        let (mut place, mut width) = (0, first(0));
        while at(place) != 0 {
            while at(place) == b'\n' {
                lines.push(Line { start: place, count: 0, width: 0, hyphen: false });
                place += 1;
            }
            let start = place;
            // Where the line can end, and how wide it is up to there.
            let mut cut = None;
            if at(place) == 0 {
                width = limit;
            }
            while width < limit {
                let joins = |place: usize| at(place - 1).is_ascii_alphabetic() && at(place + 1).is_ascii_alphabetic();
                if at(place) == b'-' && place > 0 && joins(place) {
                    cut = Some((place, width));
                }
                place += 1;
                let code = at(place);
                if code == 0 || code == b'\n' {
                    break;
                }
                width += (self.advance(code) + 0.25) as i32;
                if code == b' ' {
                    cut = Some((place, width));
                }
            }
            let code = at(place);
            if code == 0 || code == b'\n' {
                lines.push(Line { start, count: place - start, width, hyphen: false });
                place += usize::from(code == b'\n');
            } else if let Some((end, width)) = cut {
                let line = if at(end) == b' ' {
                    Line { start, count: end - start, width: width - self.advance(b' ') as i32, hyphen: false }
                } else {
                    Line { start, count: end - start + 1, width, hyphen: false }
                };
                lines.push(line);
                place = end + 1;
            } else if place <= 1 {
                return Vec::new();
            } else if place - 1 > start {
                // The letter that is too much goes to the next line, and the one before it makes room for the hyphen.
                place -= 1;
                let width = width - self.advance(code) as i32 - self.advance(at(place)) as i32;
                let width = width + self.advance(b'-') as i32;
                lines.push(Line { start, count: place - start, width, hyphen: true });
            } else {
                // Only one letter fits. The original never gets past this place.
                lines.push(Line { start, count: 1, width: first(start), hyphen: false });
                place = start + 1;
            }
            width = first(place);
        }
        lines
    }
}
