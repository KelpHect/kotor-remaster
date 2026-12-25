use ke_math::Vec3;

use crate::canvas::{Canvas, Turn};
use crate::{Border, Extent, Image, Pulse};

/// The bar at the side of a list: an arrow at each end and a thumb on a track between them.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScrollBar {
    pub extent: Extent,
    /// The track.
    pub border: Border,
    pub thumb: Option<Image>,
    /// Points up.
    pub arrow: Option<Image>,
    /// Shows the arrows only, and each only while there is something in its direction.
    pub only_arrows: bool,
    /// How many places there are to scroll to.
    pub max: i32,
    /// How much is seen at once.
    pub visible: i32,
    /// The place it is scrolled to, from 0.
    pub value: i32,
}

/// A part of a scroll bar under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollPart {
    Back,
    Forward,
    Thumb,
    PageBack,
    PageForward,
}

/// Where the parts of a bar are.
struct Parts {
    first: Extent,
    second: Extent,
    track: Extent,
    /// Inside the frame of the track.
    room: Extent,
    thumb: Extent,
}

impl ScrollBar {
    /// K1 0x004193f0.
    fn parts(&self) -> Parts {
        let bar = self.extent;
        let (width, height) = self.arrow.map_or((0, 0), |arrow| (arrow.width(), arrow.height()));
        let height = if 2 * height > bar.height { bar.height / 2 } else { height };
        let left = if width >= bar.width { bar.left } else { bar.left + (bar.width - width) / 2 };
        let first = Extent::new(left, bar.top, width.min(bar.width), height);
        let second = Extent { top: bar.top + bar.height - height, ..first };
        let track = Extent::new(bar.left, bar.top + height, bar.width, bar.height - 2 * height);
        let room = self.border.inner(track);
        let mut thumb = room;
        if self.max > 1 {
            let part = f64::from(self.visible) / f64::from(self.max + self.visible);
            thumb.height = ((part * f64::from(room.height)) as i32).max(4);
            thumb.top += self.value * (room.height - thumb.height) / (self.max - 1);
        }
        Parts { first, second, track, room, thumb }
    }

    /// How far the thumb can move.
    pub(crate) fn way(&self) -> i32 {
        let parts = self.parts();
        parts.room.height - parts.thumb.height
    }

    /// Which part lies at a point (K1 0x004197c0).
    pub(crate) fn part_at(&self, [across, along]: [i32; 2]) -> Option<ScrollPart> {
        let (parts, bar) = (self.parts(), self.extent);
        let beside = across > bar.left && across < bar.left + bar.width;
        let (thumb, room) = (parts.thumb, parts.room);
        let on_track = across > room.left && across < room.left + room.width;
        let second = parts.second.top;
        if thumb.contains([across, along]) {
            Some(ScrollPart::Thumb)
        } else if beside && along > bar.top && along <= bar.top + parts.first.height {
            Some(ScrollPart::Back)
        } else if beside && along >= second && along < bar.top + bar.height {
            Some(ScrollPart::Forward)
        } else if on_track && along > bar.top + parts.first.height && along < thumb.top {
            Some(ScrollPart::PageBack)
        } else if on_track && along > thumb.top + thumb.height && along < second {
            Some(ScrollPart::PageForward)
        } else {
            None
        }
    }

    /// K1 0x00419660.
    pub(crate) fn draw(&self, canvas: &mut Canvas, arrow_alpha: f32, pulse: &Pulse) {
        let parts = self.parts();
        if !self.only_arrows {
            self.border.draw(canvas, parts.track, 1.0, pulse);
            if let Some(thumb) = &self.thumb {
                canvas.image(thumb, parts.thumb, Turn::default(), Vec3::ONE, 1.0);
            }
        }
        let Some(arrow) = &self.arrow else { return };
        let more = self.visible < self.max;
        let end = if self.visible <= 1 && self.value != self.max { self.max + 1 } else { self.max };
        if !self.only_arrows || more && self.value >= 1 {
            canvas.image(arrow, parts.first, Turn::default(), Vec3::ONE, arrow_alpha);
        }
        if !self.only_arrows || more && self.visible + self.value < end {
            canvas.image(arrow, parts.second, Turn { upside_down: true, angle: 0.0 }, Vec3::ONE, arrow_alpha);
        }
    }
}
