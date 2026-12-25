use ke_frame::{Blend, DrawItem, DrawList, ImageId, Quad, Rect, Stage, StageView};
use ke_math::{Vec2, Vec3};

use crate::{Extent, Image};

/// Part of the display that a panel or list draws into, with a coordinate system of its own.
///
/// The original gives each of them a viewport (K1 0x004592f0): nothing is drawn outside of it, but it may itself reach
/// outside of the one it lies in.
pub(crate) struct Canvas<'a> {
    list: &'a mut DrawList,
    /// The pixel of the display at (0, 0).
    origin: Vec2,
    /// How many pixels of the display a unit of the layout is.
    scale: f32,
    size: [i32; 2],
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
    pub(crate) fn new(list: &'a mut DrawList, size: [i32; 2], origin: Vec2, scale: f32) -> Self {
        Self { list, origin, scale, size, alpha: 1.0 }
    }

    /// A canvas for something that lies at `place` in this one.
    pub(crate) fn within(&mut self, place: Extent, alpha: f32) -> Canvas<'_> {
        Canvas {
            origin: self.origin + self.scale * Vec2::new(place.left as f32, place.top as f32),
            scale: self.scale,
            size: [place.width, place.height],
            alpha: self.alpha * alpha,
            list: self.list,
        }
    }

    /// Width and height in units of the layout.
    pub(crate) fn size(&self) -> [i32; 2] {
        self.size
    }

    /// How many pixels of the display a unit of the layout is.
    pub(crate) fn scale(&self) -> f32 {
        self.scale
    }

    /// The pixels of the display that it covers.
    pub(crate) fn bounds(&self) -> Rect {
        Rect::new(self.pixel([0.0, 0.0]), self.pixel(self.size.map(|side| side as f32)))
    }

    /// The place on the display of a point given in units of the layout. Enlarged pictures and letters begin on a whole
    /// pixel, so that neighbours touch without a gap. At the original's size a centred text may lie between two pixels,
    /// as it does there.
    pub(crate) fn pixel(&self, [x, y]: [f32; 2]) -> Vec2 {
        let place = self.origin + self.scale * Vec2::new(x, y);
        if self.scale == 1.0 { place } else { Vec2::new(place.x.round(), place.y.round()) }
    }

    /// Fills all of it with one color.
    pub(crate) fn fill(&mut self, color: Vec3, alpha: f32) {
        let bounds = self.bounds();
        self.quad(corners(bounds.min, bounds.max), WHOLE, None, Blend::Alpha, color, alpha);
    }

    /// Draws a picture stretched over `place`. Nothing is drawn when `place` has no size.
    pub(crate) fn image(&mut self, image: &Image, place: Extent, turn: Turn, color: Vec3, alpha: f32) {
        if place.width <= 0 || place.height <= 0 {
            return;
        }
        let (left, top) = (place.left as f32, place.top as f32);
        let (right, bottom) = (left + place.width as f32, top + place.height as f32);
        let mut places = corners(self.pixel([left, top]), self.pixel([right, bottom]));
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
        self.quad(places, uv, Some(image.id), image.blend, color, alpha);
    }

    /// Draws a 3D picture.
    pub(crate) fn stage(&mut self, stage: &Stage, place: Extent) {
        let place = self.within(place, 1.0).bounds();
        let clip = self.bounds();
        self.list.items.push(DrawItem::Stage(Box::new(StageView { place, clip, stage: stage.clone() })));
    }

    /// Draws part of a picture between two points of the display.
    pub(crate) fn letter(&mut self, image: &Image, place: Rect, uv: Rect, color: Vec3, alpha: f32) {
        self.quad(corners(place.min, place.max), corners(uv.min, uv.max), Some(image.id), image.blend, color, alpha);
    }

    fn quad(
        &mut self,
        corners: [Vec2; 4],
        uv: [Vec2; 4],
        image: Option<ImageId>,
        blend: Blend,
        color: Vec3,
        alpha: f32,
    ) {
        let clip = self.bounds();
        let (min, max) = corners.iter().fold((corners[0], corners[0]), |(min, max), c| (min.min(*c), max.max(*c)));
        if clip.intersection(&Rect::new(min, max)).is_empty() {
            return;
        }
        let byte = |value: f32| (value * 255.0).round_ties_even().clamp(0.0, 255.0) as u8;
        let color = [byte(color.x), byte(color.y), byte(color.z), byte(self.alpha * alpha)];
        self.list.items.push(DrawItem::Quad(Quad { corners, uv, image, color, blend, clip }));
    }
}

fn corners(min: Vec2, max: Vec2) -> [Vec2; 4] {
    [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)]
}
