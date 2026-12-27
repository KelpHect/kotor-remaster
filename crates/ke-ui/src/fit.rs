use ke_formats::Game;
use ke_math::Vec2;

use crate::{Both, Extent};

/// The sizes the original can have. It draws its layouts at their own size there, in the middle of the display.
pub(crate) const ORIGINAL_SIZES: [[u32; 2]; 6] =
    [[640, 480], [800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]];

/// How tall the display is in units of K1's layouts when it doesn't have one of the original's sizes. A page of 480 covers
/// two thirds of it, and the scale is a whole number at 1440 and 2160 lines.
const HEIGHT: f32 = 720.0;

/// The size of the display that K2's layouts are made for (K2 0x009f4390).
const K2_DISPLAY: [i32; 2] = [800, 600];

/// The shape up to which K2's pages are stretched: a little wider than 16:9, so that rounding leaves no gap there.
const WIDEST: [i32; 2] = [9, 5];

/// Where a screen lies on the display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// In the middle, whatever the layout says (K1 0x0040a600, 0x0040aa00).
    ///
    /// K2 stretches its layouts so that a page covers the whole display (K2 0x0040ee40, 0x0040f620). Only the places of the
    /// controls are stretched, not the letters and the frames, and pictures that are about as tall as wide keep their shape.
    #[default]
    Middle,
    /// The same for a page that is painted on a picture, which has to keep its shape. On a display of another shape than the
    /// original's K2 doesn't stretch it, and the picture goes on at both sides as in a mirror.
    Picture,
    /// In the middle, as large as the display allows without being stretched.
    Fill,
    /// All over the display. There is a layout for each of the original's sizes, with the size at the end of its name, such
    /// as `mipc210x7`. On other displays the controls stay at the edges they are near.
    ///
    /// K2 has several layouts, too, but always stretches the smallest one to its own sizes (K2 0x00747210).
    Spread,
}

/// How the units of the layouts become pixels of the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    pub game: Game,
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
    /// How many pixels a unit is.
    pub scale: f32,
    /// Everything is as the original shows it at one of its sizes.
    pub is_original: bool,
}

/// The least that a display has to have in units. The smallest layouts of each game are made for that.
const LEAST: Both<[i32; 2]> = Both([640, 480], K2_DISPLAY);

impl Fit {
    /// `percent` is how large the player wants everything. As much of that is done as leaves all of it on the display and the
    /// letters readable.
    pub(crate) fn new(game: Game, size: [u32; 2], percent: u8) -> Self {
        let [width, height] = size.map(|side| side as f32);
        let usual = match game {
            Game::K1 if ORIGINAL_SIZES.contains(&size) => 1.0,
            Game::K1 => (height / HEIGHT).max(1.0),
            // The smallest size came with K1 only.
            Game::K2 if ORIGINAL_SIZES[1..].contains(&size) => 1.0,
            Game::K2 => (width / K2_DISPLAY[0] as f32).min(height / K2_DISPLAY[1] as f32),
        };
        let [least_width, least_height] = LEAST.of(game).map(|side| side as f32);
        let largest = (width / least_width).min(height / least_height);
        let wanted = usual * f32::from(percent) / 100.0;
        let scale = if percent == 100 { usual } else { wanted.min(largest.max(usual)).max(usual.min(1.0)) };
        let sizes = if game == Game::K1 { &ORIGINAL_SIZES[..] } else { &ORIGINAL_SIZES[1..] };
        Self { game, size, scale, is_original: scale == 1.0 && sizes.contains(&size) }
    }

    /// Width and height of the display in units.
    pub(crate) fn units(&self) -> [i32; 2] {
        self.size.map(|side| {
            let units = side as f32 / self.scale;
            match self.game {
                Game::K1 => units.round() as i32,
                // A page that covers the display may reach over its edge, but leaves no gap.
                Game::K2 => (units - 0.01).ceil() as i32,
            }
        })
    }

    /// How the places in a layout are stretched, if they are.
    pub(crate) fn stretch(&self, placement: Placement) -> Option<Stretch> {
        let is_stretched = match placement {
            Placement::Middle => true,
            Placement::Picture | Placement::Spread => self.is_original,
            Placement::Fill => false,
        };
        if self.game == Game::K1 || !is_stretched {
            return None;
        }
        let [width, height] = self.units();
        // On a display that is wider still, a page lies in the middle with black at both sides.
        let width = width.min(height * WIDEST[0] / WIDEST[1]);
        let by = [width as f32 / K2_DISPLAY[0] as f32, height as f32 / K2_DISPLAY[1] as f32];
        Some(Stretch { by, keeps_shapes: !self.is_original })
    }

    /// The pixel of the display where the upper left corner of a panel lies, and its scale. A panel that doesn't fit the
    /// display is made smaller.
    pub(crate) fn place(&self, placement: Placement, extent: Extent) -> (Vec2, f32) {
        if placement == Placement::Spread || placement == Placement::Picture && self.game == Game::K2 {
            return (Vec2::ZERO, self.scale);
        }
        let display = Vec2::new(self.size[0] as f32, self.size[1] as f32);
        let size = Vec2::new(extent.width.max(1) as f32, extent.height.max(1) as f32);
        let largest = (display.x / size.x).min(display.y / size.y);
        let [width, height] = self.units();
        let scale = if placement == Placement::Fill {
            largest
        } else if extent.width <= width && extent.height <= height {
            self.scale
        } else {
            self.scale.min(largest)
        };
        let free = ((display - size * scale) / 2.0).max(Vec2::ZERO);
        (Vec2::new(free.x.floor(), free.y.floor()), scale)
    }
}

/// How the places in K2's layouts are stretched to the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stretch {
    /// Sideways and up and down.
    by: [f32; 2],
    /// Whether small things keep their shape. The original stretches them, too, but its own sizes are all about as wide as the
    /// layouts.
    keeps_shapes: bool,
}

/// How large something can be that keeps its shape: the pictures of things, faces, cards, and what lies on them.
const SMALL: i32 = 110;

impl Stretch {
    /// Where something of a layout goes (K2 0x0040f620).
    pub(crate) fn place(&self, home: Extent) -> Extent {
        let along = |length: i32, by: f32| (f64::from(length) * f64::from(by)) as i32;
        let [across, down] = self.by;
        Extent::new(
            along(home.left, across),
            along(home.top, down),
            along(home.width, across),
            along(home.height, down),
        )
    }

    /// Stretches the places of all controls. Small ones that are about as tall as wide only move, together with those they
    /// touch: the bars beside a face stay at the face.
    pub(crate) fn place_all(&self, homes: &mut [Extent]) {
        let is_small = |home: &Extent| {
            let (short, long) = (home.width.min(home.height), home.width.max(home.height));
            self.keeps_shapes && short > 0 && long <= SMALL && 2 * short >= long
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (number, home) in homes.iter().enumerate().filter(|(_, home)| is_small(home)) {
            let (near, far): (Vec<_>, Vec<_>) =
                groups.into_iter().partition(|group| group.iter().any(|member| belong_together(&homes[*member], home)));
            groups = far;
            groups.push(near.into_iter().flatten().chain([number]).collect());
        }
        let old = homes.to_vec();
        for (home, old) in homes.iter_mut().zip(&old) {
            *home = self.place(*old);
        }
        for members in groups {
            let place = members.iter().map(|member| old[*member]).reduce(|all, home| all.union(home));
            let Some(place) = place else { continue };
            let new = self.place(place);
            let way = |new: i32, new_length: i32, old: i32, old_length: i32| new - old + (new_length - old_length) / 2;
            let way =
                [way(new.left, new.width, place.left, place.width), way(new.top, new.height, place.top, place.height)];
            for member in members {
                homes[member] = old[member].moved(way);
            }
        }
    }
}

/// Whether two small things touch and are no neighbours of the same kind, such as the cards in a row, each of which has a
/// place of its own.
fn belong_together(one: &Extent, other: &Extent) -> bool {
    let common = one.intersection(*other);
    let is_same = [one.width, one.height] == [other.width, other.height];
    let is_beside = 2 * common.width * common.height < one.width * one.height;
    common.width >= 0 && common.height >= 0 && !(is_same && is_beside)
}

/// The end of the names of layouts that are made for one size of the display, and that size.
const MADE_FOR: [(&str, [i32; 2]); 5] = [
    ("8x6", [800, 600]),
    ("10x7", [1024, 768]),
    ("12x9", [1280, 960]),
    ("12x10", [1280, 1024]),
    ("16x12", [1600, 1200]),
];

/// The end of the names of the layouts that suit a display of so many units best, the best one first.
pub(crate) fn made_for(game: Game, [width, height]: [i32; 2]) -> impl Iterator<Item = &'static str> {
    let mut sizes = MADE_FOR;
    if game == Game::K1 {
        sizes.sort_by_key(|(_, size)| ((size[1] - height).abs(), (size[0] - width).abs()));
    }
    sizes.into_iter().map(|(name, _)| name)
}

/// Moves something that lies at `place` and is `length` long to where it belongs when the display grows from `old` to
/// `new` in this direction.
///
/// It keeps its distance to the edge it is near. In the middle it stays in the middle, or grows when it takes much of the
/// room. That is how the layouts of both games for the different sizes differ, but for a few units.
pub(crate) fn spread(place: i32, length: i32, old: i32, new: i32) -> (i32, i32) {
    let (before, after) = (place, old - place - length);
    let more = new - old;
    if 3 * (before - after).abs() > before + after {
        (if before < after { place } else { place + more }, length)
    } else if 5 * length >= 2 * old {
        (place, length + more)
    } else {
        (place + more / 2, length)
    }
}
