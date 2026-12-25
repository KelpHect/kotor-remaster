use ke_formats::Game;
use ke_frame::{Blend, DrawItem, DrawList, Filter, Quad, Rect, Stage, StageView};
use ke_math::Vec2;

use crate::color::{self, Color};
use crate::fit::Fit;
use crate::{Extent, Image};

/// Part of the display that a panel or list draws into, with a coordinate system of its own.
///
/// The original gives each of them a viewport (K1 0x004592f0): nothing is drawn outside of it, but it may itself reach
/// outside of the one it lies in.
pub(crate) struct Canvas<'a> {
    list: &'a mut DrawList,
    /// The game whose colors are taken.
    game: Game,
    /// The pixel of the display at (0, 0).
    origin: Vec2,
    /// How many pixels of the display a unit of the layout is.
    scale: f32,
    size: [i32; 2],
    clip: Rect,
    alpha: f32,
}

/// How a picture is turned before it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Turn {
    /// Top and bottom change places.
    pub upside_down: bool,
    /// Degrees against the clock.
    pub angle: f32,
}

impl Turn {
    pub(crate) const fn by(angle: f32) -> Self {
        Self { upside_down: false, angle }
    }
}

/// The corners of a whole picture, in the order of [`Quad::corners`].
const WHOLE: [Vec2; 4] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0)];

impl<'a> Canvas<'a> {
    /// The whole display.
    pub(crate) fn new(list: &'a mut DrawList, fit: &Fit, origin: Vec2, scale: f32) -> Self {
        let clip = Rect::new(Vec2::ZERO, Vec2::new(fit.size[0] as f32, fit.size[1] as f32));
        Self { list, game: fit.game, origin, scale, size: fit.size.map(|side| side as i32), clip, alpha: 1.0 }
    }

    /// A canvas for something that lies at `place` in this one.
    pub(crate) fn within(&mut self, place: Extent, alpha: f32) -> Canvas<'_> {
        let (left, top) = (place.left, place.top);
        let corner = self.pixel([left + place.width, top + place.height]);
        Canvas {
            origin: self.origin + self.scale * Vec2::new(left as f32, top as f32),
            scale: self.scale,
            size: [place.width, place.height],
            clip: Rect::new(self.pixel([left, top]), corner),
            alpha: self.alpha * alpha,
            list: self.list,
            ..*self
        }
    }

    /// The same place, but nothing is drawn outside of `window`, if there is one.
    pub(crate) fn through(&mut self, window: Option<Extent>) -> Canvas<'_> {
        let clip = window.map_or(self.clip, |window| {
            let min = self.pixel([window.left, window.top]);
            let max = self.pixel([window.left + window.width, window.top + window.height]);
            self.clip.intersection(&Rect::new(min, max))
        });
        Canvas { list: self.list, clip, ..*self }
    }

    /// A canvas that begins at a place between the units.
    pub(crate) fn moved(&mut self, way: Vec2) -> Canvas<'_> {
        Canvas { origin: self.origin + self.scale * way, list: self.list, ..*self }
    }

    /// Width and height in units of the layout.
    pub(crate) fn size(&self) -> [i32; 2] {
        self.size
    }

    /// The game whose interface this is.
    pub(crate) fn game(&self) -> Game {
        self.game
    }

    /// The place on the display of a point given in units of the layout. Enlarged pictures begin on a whole pixel, so that
    /// neighbours touch without a gap.
    fn pixel(&self, [x, y]: [i32; 2]) -> Vec2 {
        self.pixel_at(Vec2::new(x as f32, y as f32))
    }

    fn pixel_at(&self, place: Vec2) -> Vec2 {
        let place = self.origin + self.scale * place;
        Vec2::new(place.x.round(), place.y.round())
    }

    /// Fills all of it with one color.
    pub(crate) fn fill(&mut self, color: impl Into<Color>, alpha: f32) {
        self.quad(corners(self.clip.min, self.clip.max), WHOLE, None, color.into(), alpha);
    }

    /// Draws a picture stretched over `place`. Nothing is drawn when `place` has no size.
    pub(crate) fn image(&mut self, image: &Image, place: Extent, turn: Turn, color: Color, alpha: f32) {
        let vector = |x: i32, y: i32| Vec2::new(x as f32, y as f32);
        let (min, size) = (vector(place.left, place.top), vector(place.width, place.height));
        self.picture(Some(image), Rect::new(min, min + size), turn, color, alpha);
    }

    /// Draws a picture, or a plain color, stretched over a place that doesn't have to begin on a unit.
    pub(crate) fn picture(&mut self, image: Option<&Image>, place: Rect, turn: Turn, color: Color, alpha: f32) {
        if place.is_empty() {
            return;
        }
        let mut places = corners(self.pixel_at(place.min), self.pixel_at(place.max));
        let angle = turn.angle.rem_euclid(360.0);
        // A quarter turn moves the picture's corners around inside the same rectangle (K1 0x004599b0).
        let quarters = if angle % 90.0 == 0.0 { (angle / 90.0) as usize } else { 0 };
        if angle % 90.0 != 0.0 {
            let (sin, cos) = angle.to_radians().sin_cos();
            let center = (places[0] + places[2]) / 2.0;
            for corner in &mut places {
                let from_center = *corner - center;
                *corner = center
                    + Vec2::new(cos * from_center.x + sin * from_center.y, cos * from_center.y - sin * from_center.x);
            }
        }
        let uv = [0, 1, 2, 3].map(|corner| {
            let corner = WHOLE[(corner + 4 - quarters) % 4];
            if turn.upside_down { Vec2::new(corner.x, 1.0 - corner.y) } else { corner }
        });
        self.quad(places, uv, image.map(|image| (image, image.filter)), color, alpha);
    }

    /// Draws a picture with left and right exchanged.
    pub(crate) fn mirrored(&mut self, image: &Image, place: Extent) {
        let min = self.pixel([place.left, place.top]);
        let max = self.pixel([place.left + place.width, place.top + place.height]);
        let uv = WHOLE.map(|corner| Vec2::new(1.0 - corner.x, corner.y));
        self.quad(corners(min, max), uv, Some((image, image.filter)), color::WHITE, 1.0);
    }

    /// Draws a 3D picture.
    pub(crate) fn stage(&mut self, stage: &Stage, place: Extent) {
        let place = self.within(place, 1.0).clip;
        let clip = self.clip;
        self.list.items.push(DrawItem::Stage(Box::new(StageView { place, clip, stage: stage.clone() })));
    }

    /// Draws the part `uv` of a picture as a letter.
    ///
    /// `size` is how large it is on the layout, with 1 for a pixel of the picture. At the original's size a centred text may
    /// lie between two pixels, as it does there. Otherwise letters keep their distances to each other exactly, and their
    /// lines begin on a whole pixel.
    pub(crate) fn letter(&mut self, image: &Image, size: f32, place: Rect, uv: Rect, color: Color, alpha: f32) {
        let mut min = self.origin + self.scale * place.min;
        let size = self.scale * size;
        let filter = if size == 1.0 {
            image.filter
        } else {
            min.y = min.y.round();
            if size > 1.0 { Filter::Sharp } else { Filter::Linear }
        };
        let max = min + self.scale * (place.max - place.min);
        self.quad(corners(min, max), corners(uv.min, uv.max), Some((image, filter)), color, alpha);
    }

    fn quad(&mut self, corners: [Vec2; 4], uv: [Vec2; 4], image: Option<(&Image, Filter)>, color: Color, alpha: f32) {
        let (clip, color) = (self.clip, color.of(self.game));
        let (min, max) = corners.iter().fold((corners[0], corners[0]), |(min, max), c| (min.min(*c), max.max(*c)));
        if clip.intersection(&Rect::new(min, max)).is_empty() {
            return;
        }
        let byte = |value: f32| (value * 255.0).round_ties_even().clamp(0.0, 255.0) as u8;
        let color = [byte(color.x), byte(color.y), byte(color.z), byte(self.alpha * alpha)];
        self.list.items.push(DrawItem::Quad(Quad {
            corners,
            uv,
            image: image.map(|(image, _)| image.id),
            filter: image.map_or(Filter::Linear, |(_, filter)| filter),
            color,
            blend: image.map_or(Blend::Alpha, |(image, _)| image.blend),
            clip,
        }));
    }
}

fn corners(min: Vec2, max: Vec2) -> [Vec2; 4] {
    [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)]
}
