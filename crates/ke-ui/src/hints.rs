use std::sync::Arc;

use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::control::Kind;
use crate::fit::Fit;
use crate::panel::Panel;
use crate::source::Library;
use crate::text::{Alignment, Text};
use crate::{Both, Extent, Look, PadButton, Placement, Pulse, color};

/// What the buttons of a controller do on the topmost screen, at the lower edge of the display. The original has nothing like
/// it on a PC. It is there only while the player uses a controller.
#[derive(Debug, Default)]
pub(crate) struct Hints {
    /// The layout from which the letters come, loaded when they are needed for the first time.
    panel: Option<Panel>,
    texts: Vec<Text>,
}

/// What a button does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Hint {
    /// The same as this control, whose text says it.
    Control(usize),
    Text(Arc<str>),
    /// The usual buttons mean something else here.
    Own,
}

/// The texts for the buttons that do the same on most screens (K1 and K2 have both).
pub(crate) const SELECT: u32 = 236;
pub(crate) const BACK: u32 = 38624;

/// How far it is from a button to what it does, and from there to the next one, in units.
const NEAR: i32 = 5;
const FAR: i32 = 18;
/// How far the strip reaches over its letters.
const MARGIN: i32 = 2;

/// What a button is called, and its color on most controllers.
fn sign(button: PadButton) -> (&'static str, Vec3) {
    let plain = Vec3::splat(0.85);
    match button {
        PadButton::A => ("A", Vec3::new(0.35, 0.85, 0.25)),
        PadButton::B => ("B", Vec3::new(0.95, 0.25, 0.2)),
        PadButton::X => ("X", Vec3::new(0.3, 0.55, 1.0)),
        PadButton::Y => ("Y", Vec3::new(1.0, 0.8, 0.15)),
        PadButton::Start => ("Start", plain),
        PadButton::Back => ("Back", plain),
        PadButton::LeftShoulder => ("LB", plain),
        PadButton::RightShoulder => ("RB", plain),
        PadButton::LeftTrigger => ("LT", plain),
        PadButton::RightTrigger => ("RT", plain),
        PadButton::LeftStick => ("LS", plain),
        PadButton::RightStick => ("RS", plain),
        PadButton::Up | PadButton::Down | PadButton::Left | PadButton::Right => ("+", plain),
        PadButton::ScrollUp | PadButton::ScrollDown => ("RS", plain),
    }
}

impl Hints {
    /// Forgets the letters, which the player has made larger or smaller.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn draw(
        &mut self,
        library: &mut Library,
        fit: &Fit,
        hints: &[(PadButton, Arc<str>)],
        canvas: &mut Canvas,
        pulse: &Pulse,
    ) {
        if self.panel.is_none() {
            let look = Look { layout: "tooltip", placement: Placement::Spread, ..Look::default() };
            self.panel = Panel::load(library, &look, fit);
        }
        let Some(control) = self.panel.as_ref().and_then(|panel| panel.controls.first()) else { return };
        let Kind::Face(face) = &control.kind else { return };
        self.texts.resize_with(hints.len() * 2, || {
            let mut text = face.text.clone();
            text.alignment = Alignment::default();
            text
        });
        let words = hints.iter().flat_map(|(button, does)| {
            let (name, color) = sign(*button);
            [(name, Both(color, color), NEAR), (&**does, color::WHITE, FAR)]
        });
        let mut parts = Vec::new();
        let (mut width, mut height) = (0, 0);
        for (text, (content, color, space)) in self.texts.iter_mut().zip(words) {
            text.set(content);
            let size = [text.width(), text.height(i16::MAX.into())];
            parts.push((width, size, color));
            width += size[0] + space;
            height = height.max(size[1]);
        }
        let [across, down] = fit.units();
        let left = (across - width + FAR) / 2;
        let strip = Extent::new(left - NEAR, down - height - 2 * MARGIN, width - FAR + 2 * NEAR, height + 2 * MARGIN);
        canvas.within(strip, 1.0).fill(Vec3::ZERO, 0.75);
        for (text, (start, [width, _], color)) in self.texts.iter_mut().zip(parts) {
            // A word gets more room than it needs: one of a single letter would vanish in a tight box.
            let place = Extent::new(left + start, strip.top + MARGIN, width + across, height);
            text.draw(canvas, place, color, 1.0, pulse);
        }
    }

    /// Which of the usual hints a screen has whose buttons do what they do on most.
    pub(crate) fn usual(library: &mut Library) -> [(PadButton, Arc<str>); 2] {
        [(PadButton::A, library.text(SELECT)), (PadButton::B, library.text(BACK))]
    }
}
