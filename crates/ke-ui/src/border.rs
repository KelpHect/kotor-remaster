use crate::canvas::{Canvas, Turn};
use crate::color::{self, Color};
use crate::{Both, Extent, Image, Pulse};

/// A frame with a filling: the look of a control in one of its states.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Border {
    /// Drawn in the four corners, turned by a quarter from one to the next, or in K2 mirrored.
    pub corner: Option<Image>,
    /// Repeated along the four sides.
    pub edge: Option<Image>,
    /// Drawn inside the frame.
    pub fill: Option<Image>,
    /// How the filling covers its place.
    pub fill_style: FillStyle,
    /// How thick the frame is. 0 means as thick as its pictures.
    pub dimension: i32,
    /// How far a text may reach into the frame, sideways and up and down.
    pub inner_offset: [i32; 2],
    /// Multiplied with the colors of the pictures.
    pub color: Color,
    /// How the filling is turned, in degrees against the clock.
    pub angle: f32,
    /// Whether the frame brightens and dims.
    pub frame_pulses: bool,
    /// Whether the filling brightens and dims.
    pub fill_pulses: bool,
}

/// How a filling covers its place (K1 0x004168c0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillStyle {
    /// The picture is repeated as often as it fits, and each copy is stretched a little so that no gap is left.
    #[default]
    Tiled,
    /// The picture keeps its size and lies in the middle. Where it is larger than its place it is made smaller.
    Centered,
    /// One picture covers everything.
    Stretched,
}

/// How much of a side is covered by a row of tiles.
struct Row {
    count: i32,
    length: i32,
    /// So many tiles are one longer than the others.
    longer: i32,
}

impl Row {
    /// Tiles of a length that share a side among them.
    ///
    /// For each tile the original (K1 0x004168c0) takes `taken` off the side, which differs from the length only for
    /// corners that aren't square.
    fn new(side: i32, tile: i32, taken: i32) -> Self {
        if side <= 0 {
            return Self { count: 0, length: 0, longer: 0 };
        }
        let mut count = if tile == 0 { 0 } else { side / tile };
        if count == 0 && tile / 2 <= side {
            count = 1;
        }
        let rest = side - taken * count;
        let share = if count == 0 { 0 } else { rest / count };
        Self { count, length: tile + share, longer: rest - count * share }
    }

    /// The length of each tile.
    fn lengths(&self) -> impl Iterator<Item = i32> {
        let (length, mut longer) = (self.length, self.longer);
        (0..self.count).map(move |_| {
            // A rest below zero never gets to zero by counting down, so every tile is longer then.
            let more = i32::from(longer != 0);
            longer -= more;
            length + more
        })
    }
}

impl Border {
    /// Only a filling, in its own colors.
    pub(crate) fn picture(fill_style: FillStyle) -> Self {
        Self { fill_style, color: color::WHITE, ..Self::default() }
    }

    /// The thickness of the frame (K1 0x00414cd0).
    fn thickness(&self) -> i32 {
        match (self.dimension, &self.corner, &self.edge) {
            (0, Some(corner), Some(_)) => corner.height(),
            (dimension, ..) => dimension,
        }
    }

    /// The place inside the frame, where a text goes (K1 0x00415240, K2 0x00414d80).
    pub fn inner(&self, outer: Extent) -> Extent {
        let thickness = self.thickness();
        // Along one axis: where the inside starts and how long it is.
        let axis = |start: i32, length: i32| {
            let inside = length - 2 * thickness;
            if inside > 0 && thickness / 2 <= inside { (start + thickness, inside) } else { (start + length / 2, 0) }
        };
        let (left, width) = axis(outer.left, outer.width);
        let (top, height) = axis(outer.top, outer.height);
        let [sideways, down] = self.inner_offset;
        let sideways = sideways.min(thickness);
        Extent { left: left - sideways, top: top - down, width: width + 2 * sideways, height: height + 2 * down }
    }

    /// Draws it over `place` (K1 0x004168c0).
    pub(crate) fn draw(&self, canvas: &mut Canvas, place: Extent, alpha: f32, pulse: &Pulse) {
        if place.width == 0 || place.height == 0 {
            return;
        }
        let frame_alpha = if self.frame_pulses { pulse.lit } else { alpha };
        let fill_alpha = if self.fill_pulses { pulse.lit } else { alpha };
        let inside = match &self.corner {
            Some(corner) => self.draw_frame(canvas, corner, place, frame_alpha),
            None => place,
        };
        if let Some(fill) = &self.fill {
            self.draw_fill(canvas, fill, inside, fill_alpha);
        }
    }

    /// Draws corners and edges and returns the place between them.
    fn draw_frame(&self, canvas: &mut Canvas, corner: &Image, place: Extent, alpha: f32) -> Extent {
        let thickness = self.thickness();
        // The thickness is 0 only for corners without edges.
        let [corner_width, corner_height] =
            if thickness == 0 { [corner.width(), corner.height()] } else { [thickness; 2] };
        let across = Row::new(place.width - 2 * corner_width, corner_width, corner_width);
        let down = Row::new(place.height - 2 * corner_height, corner_width, corner_height);
        // Without room for a tile the corners meet in the middle.
        let left = if across.count != 0 { corner_width } else { place.width / 2 };
        let top = if down.count != 0 { corner_height } else { place.height / 2 };
        let right = if across.count != 0 { left } else { place.width - left };
        let bottom = if down.count != 0 { top } else { place.height - top };
        let (right_start, bottom_start) = (place.left + place.width - right, place.top + place.height - bottom);

        // K2 0x00415300.
        let mirrored = |angle| Turn { upside_down: true, angle };
        let [lower_left, upper_right] =
            Both([Turn::by(90.0), Turn::by(270.0)], [mirrored(0.0), mirrored(180.0)]).of(canvas.game());
        let mut put = |image: &Image, left, top, width, height, turn| {
            canvas.image(image, Extent { left, top, width, height }, turn, self.color, alpha);
        };
        put(corner, place.left, place.top, left, top, Turn::by(0.0));
        put(corner, place.left, bottom_start, left, bottom, lower_left);
        put(corner, right_start, bottom_start, right, bottom, Turn::by(180.0));
        put(corner, right_start, place.top, right, top, upper_right);
        if let Some(edge) = &self.edge {
            let mut start = place.left + left;
            for length in across.lengths() {
                put(edge, start, place.top, length, top, Turn::by(0.0));
                put(edge, start, bottom_start, length, bottom, Turn::by(180.0));
                start += length;
            }
            let mut start = place.top + top;
            for length in down.lengths() {
                put(edge, place.left, start, left, length, Turn::by(90.0));
                put(edge, right_start, start, right, length, Turn::by(270.0));
                start += length;
            }
        }
        Extent {
            left: place.left + left,
            top: place.top + top,
            width: place.width - left - right,
            height: place.height - top - bottom,
        }
    }

    fn draw_fill(&self, canvas: &mut Canvas, fill: &Image, place: Extent, alpha: f32) {
        let mut put = |place| canvas.image(fill, place, Turn::by(self.angle), self.color, alpha);
        match self.fill_style {
            FillStyle::Stretched => put(place),
            FillStyle::Centered => {
                let axis = |start, room: i32, size: i32| {
                    if size < room { (start + (room - size) / 2, size) } else { (start, room) }
                };
                let (left, width) = axis(place.left, place.width, fill.width());
                let (top, height) = axis(place.top, place.height, fill.height());
                put(Extent { left, top, width, height });
            }
            FillStyle::Tiled => {
                // K1 0x004155b0. A place smaller than the picture gets one, squeezed.
                let tiles = |room: i32, size: i32| {
                    let count = room / size;
                    if count == 0 { vec![room] } else { Row::new(room, size, size).lengths().collect() }
                };
                if fill.width() == 0 || fill.height() == 0 {
                    return;
                }
                let rows = tiles(place.height, fill.height());
                let mut left = place.left;
                for width in tiles(place.width, fill.width()) {
                    let mut top = place.top;
                    for height in &rows {
                        put(Extent { left, top, width, height: *height });
                        top += height;
                    }
                    left += width;
                }
            }
        }
    }
}
