/// The brightness of everything that brightens and dims. All of it does so together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulse {
    /// For controls that are lit, and for frames, fillings and texts whose layout says so.
    pub lit: f32,
    /// For the arrows of scroll bars.
    pub arrows: f32,
}

/// Seconds from bright to dim.
const HALF: f64 = 0.75;

impl Pulse {
    /// The brightness after so many seconds: from full down to 0.4 (K1 0x00414a50) or 0.2 (0x00418300) and back.
    pub fn at(seconds: f64) -> Self {
        let phase = seconds.rem_euclid(2.0 * HALF) / HALF;
        let dimmed = if phase < 1.0 { phase } else { 2.0 - phase } as f32;
        Self { lit: 1.0 - 0.6 * dimmed, arrows: 1.0 - 0.8 * dimmed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dims_and_brightens() {
        for (seconds, lit, arrows) in
            [(0.0, 1.0, 1.0), (0.375, 0.7, 0.6), (0.75, 0.4, 0.2), (1.125, 0.7, 0.6), (3.0, 1.0, 1.0)]
        {
            let pulse = Pulse::at(seconds);
            assert!((pulse.lit - lit).abs() < 1e-5 && (pulse.arrows - arrows).abs() < 1e-5, "{seconds}: {pulse:?}");
        }
    }
}
