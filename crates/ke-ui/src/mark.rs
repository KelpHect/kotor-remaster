use ke_frame::Rect;
use ke_math::Vec2;

use crate::canvas::{Canvas, Turn};
use crate::color::{self, Color};
use crate::text::Text;
use crate::{Extent, Image, Pulse};

/// Something that a screen draws itself, because no control of its layout has the place for it: the mark on the target, a
/// number over a head.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub spot: Spot,
    pub what: Paint,
}

#[derive(Clone, Debug)]
pub(crate) enum Paint {
    /// A picture, or without one a plain area.
    Picture(Option<Image>),
    /// A text, broken into lines for the width of its spot.
    Text(Box<Text>),
}

/// Where and how a screen draws something itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The upper left corner, in units of the layout. It doesn't have to lie on a whole one.
    pub min: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// How a picture is turned, in degrees against the clock.
    pub turn: f32,
    /// The color of a text or an area, or what the colors of a picture are multiplied with.
    pub color: Color,
    /// From 0, where nothing of it is seen, to 1.
    pub alpha: f32,
    /// Nothing is drawn outside of this.
    pub window: Option<Extent>,
    /// What has a higher level lies on top. Controls have 0, and come before what the screen draws on the same level.
    pub level: i32,
}

impl Spot {
    /// A place as it is, over the controls.
    pub fn new(min: Vec2, size: Vec2) -> Self {
        Self { min, size, turn: 0.0, color: color::WHITE, alpha: 1.0, window: None, level: 0 }
    }
}

impl From<Extent> for Spot {
    fn from(place: Extent) -> Self {
        let vector = |x: i32, y: i32| Vec2::new(x as f32, y as f32);
        Self::new(vector(place.left, place.top), vector(place.width, place.height))
    }
}

impl Mark {
    pub(crate) fn draw(&mut self, canvas: &mut Canvas, pulse: &Pulse) {
        let Spot { min, size, turn, color, alpha, window, level: _ } = self.spot;
        let mut canvas = canvas.through(window);
        match &mut self.what {
            Paint::Picture(image) => {
                canvas.picture(image.as_ref(), Rect::new(min, min + size), Turn::by(turn), color, alpha);
            }
            Paint::Text(text) => {
                let place = Extent::new(0, 0, size.x as i32, size.y as i32);
                text.draw(&mut canvas.moved(min), place, color, alpha, pulse);
            }
        }
    }
}
