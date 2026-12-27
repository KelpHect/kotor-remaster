use std::time::Duration;

use ke_graph::Extent;

/// How large the world is drawn, compared with the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingSize {
    /// As large as the graphics card manages in time, down to half the width and height of the display.
    Automatic,
    /// As large as it is shown.
    Native,
    /// Two thirds of the width and height.
    Quality,
    /// Ten seventeenths of them.
    Balanced,
    /// Half of them.
    Performance,
}

impl DrawingSize {
    /// The one for the number in [`GraphicsSettings::drawing_size`](ke_frame::GraphicsSettings::drawing_size).
    pub(crate) fn of_setting(number: u8) -> Self {
        match number {
            0 => Self::Automatic,
            2 => Self::Quality,
            3 => Self::Balanced,
            4 => Self::Performance,
            _ => Self::Native,
        }
    }

    /// The size to draw at for a display.
    pub(crate) fn of(self, display: Extent, measured: &Measured) -> Extent {
        let (parts, all) = match self {
            Self::Automatic => (Measured::PARTS[measured.step], Measured::PARTS[0]),
            Self::Native => (1, 1),
            Self::Quality => (2, 3),
            Self::Balanced => (10, 17),
            Self::Performance => (1, 2),
        };
        Extent::new((display.width * parts).div_ceil(all), (display.height * parts).div_ceil(all))
    }
}

/// Finds the largest size that the graphics card can draw in time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Measured {
    /// The place in [`Self::PARTS`].
    step: usize,
    /// So many of the next times are still those of frames of the size before.
    old: u32,
    /// So many frames in a row were too slow, or would have been fast enough in the next larger size.
    late: u32,
    early: u32,
}

impl Measured {
    /// The sizes, in tenths of the width and height. Few steps: each new size needs new textures.
    const PARTS: [u32; 6] = [10, 9, 8, 7, 6, 5];
    /// The frames that are on their way when a size changes, and some more.
    const ON_THE_WAY: u32 = 6;
    /// One slow frame is an accident, such as a texture that arrives.
    const TOO_LATE: u32 = 4;
    /// Going back takes longer, or the picture would change all the time.
    const EARLY_ENOUGH: u32 = 60;

    /// Learns how long the card has worked on the last frame that it has finished, of the time that there is for one.
    pub(crate) fn learn(&mut self, time: Duration, available: Duration) {
        if self.old > 0 {
            self.old -= 1;
            return;
        }
        // The time goes with the number of pixels. What doesn't leaves some of it unused.
        let in_step = |step: usize| time.mul_f32((Self::PARTS[step] as f32 / Self::PARTS[self.step] as f32).powi(2));
        let larger = self.step.saturating_sub(1);
        let is_late = time > available.mul_f32(0.95);
        let is_early = self.step > 0 && in_step(larger) < available.mul_f32(0.8);
        self.late = if is_late { self.late + 1 } else { 0 };
        self.early = if is_early { self.early + 1 } else { 0 };
        let last = Self::PARTS.len() - 1;
        let step = if self.late >= Self::TOO_LATE {
            (self.step..=last).find(|step| in_step(*step) < available.mul_f32(0.85)).unwrap_or(last)
        } else if self.early >= Self::EARLY_ENOUGH {
            larger
        } else {
            self.step
        };
        if step != self.step {
            *self = Self { step, old: Self::ON_THE_WAY, ..Self::default() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVAILABLE: Duration = Duration::from_micros(16_667);

    /// The width that a card ends with that needs so many milliseconds for a frame of the size of the display, and how often
    /// the size changed on the way.
    fn settle(measured: &mut Measured, whole: f32) -> (u32, u32) {
        let display = Extent::new(1000, 500);
        let width = |measured: &Measured| DrawingSize::Automatic.of(display, measured).width;
        let mut changes = 0;
        for _ in 0..1000 {
            let before = width(measured);
            let share = before as f32 / 1000.0;
            measured.learn(Duration::from_secs_f32((1.0 + (whole - 1.0) * share * share) / 1e3), AVAILABLE);
            changes += u32::from(width(measured) != before);
        }
        (width(measured), changes)
    }

    #[test]
    fn a_slow_card_draws_less_and_a_fast_one_everything() {
        let mut measured = Measured::default();
        assert_eq!(settle(&mut measured, 8.0), (1000, 0));
        assert_eq!(settle(&mut measured, 20.0), (800, 1));
        assert_eq!(settle(&mut measured, 20.0), (800, 0), "it stays there");
        assert_eq!(settle(&mut measured, 90.0).0, 500, "half is the least");
        assert_eq!(settle(&mut measured, 8.0), (1000, 5), "back again step by step");
    }

    #[test]
    fn a_single_slow_frame_changes_nothing() {
        let mut measured = Measured::default();
        for frame in 0..100 {
            measured.learn(Duration::from_millis(if frame % 10 == 0 { 50 } else { 5 }), AVAILABLE);
        }
        assert_eq!(measured.step, 0);
    }
}
