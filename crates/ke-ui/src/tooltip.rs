use std::sync::Arc;

use ke_math::Vec2;

use crate::canvas::Canvas;
use crate::control::Kind;
use crate::fit::Fit;
use crate::panel::Panel;
use crate::source::Library;
use crate::{Extent, Look, Placement, Pulse};

/// The little box that explains a control when the pointer rests on it.
#[derive(Debug, Default)]
pub(crate) struct Tooltip {
    /// Loaded when it is needed for the first time.
    panel: Option<Panel>,
    /// What is under the pointer.
    target: Option<Target>,
    /// For how long the pointer has not moved.
    rest: f32,
    /// Where the pointer was when the box came up.
    shown_at: Option<Vec2>,
    /// After a click there is no box until the pointer goes to another control.
    is_quiet: bool,
}

/// Something that can be explained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    /// The number of its screen.
    pub layer: u32,
    /// The control.
    pub control: usize,
    /// The row, in a list.
    pub row: Option<usize>,
}

/// For how many seconds the pointer has to rest (`TooltipDelay Sec` in the settings file of the original).
const DELAY: f32 = 1.0;

/// How far the box is from the pointer, how much larger it is than its text, and how far it stays from the edges of the
/// display (K1 0x00624af0).
const DISTANCE: i32 = 15;
const FRAME: i32 = 8;
const MARGIN: i32 = 2;

const LAYOUT: &str = "tooltip";

impl Tooltip {
    /// The pointer moved, and this is under it now (K1 0x0040c1e0, 0x004189a0).
    pub(crate) fn pointer_moved(&mut self, target: Option<Target>) {
        if self.target != target {
            *self = Self { panel: self.panel.take(), target, ..Self::default() };
        }
        self.rest = 0.0;
    }

    /// The player clicked or turned the wheel (K1 0x0040c570, 0x0040c650).
    pub(crate) fn interrupt(&mut self) {
        (self.is_quiet, self.shown_at) = (true, None);
    }

    /// Time passes. The box comes at once while the player asks for it.
    pub(crate) fn tick(&mut self, seconds: f32, pointer: Option<Vec2>, is_asked: bool) {
        self.rest += seconds;
        if (self.rest >= DELAY || is_asked) && !self.is_quiet && self.shown_at.is_none() {
            self.shown_at = pointer;
        }
    }

    /// What is explained right now.
    pub(crate) fn shown(&self) -> Option<Target> {
        self.target.filter(|_| self.shown_at.is_some())
    }

    pub(crate) fn draw(
        &mut self,
        library: &mut Library,
        fit: &Fit,
        text: &Arc<str>,
        canvas: &mut Canvas,
        pulse: &Pulse,
    ) {
        if self.panel.is_none() {
            let look = Look { layout: LAYOUT, placement: Placement::Spread, ..Look::default() };
            self.panel = Panel::load(library, &look, fit);
        }
        let (Some(panel), Some(pointer)) = (&mut self.panel, self.shown_at) else { return };
        let Some(control) = panel.controls.first_mut() else { return };
        let Kind::Face(face) = &mut control.kind else { return };
        face.text.set(text);
        // As narrow as it can be without more lines (K1 0x00414f10).
        let mut width = control.home.width - FRAME;
        let height = face.text.height(width);
        while width > 10 && face.text.height(width - 10) == height {
            width -= 10;
        }
        let size = [width + FRAME, height + FRAME];
        let display = fit.units();
        let pointer = pointer / fit.scale;
        let along = |pointer: f32, size: i32, display: i32| {
            let place = pointer as i32 + DISTANCE;
            if place + size >= display { display - size - MARGIN } else { place }
        };
        let (left, top) = (along(pointer.x, size[0], display[0]), along(pointer.y, size[1], display[1]));
        control.wish.place = Some(Extent::new(left, top, size[0], size[1]));
        control.wish.text = Some(text.clone());
        panel.resize(display[0], display[1]);
        panel.draw(canvas, pulse);
    }
}
