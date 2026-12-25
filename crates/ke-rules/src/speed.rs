use crate::{Change, Effect, EffectKind, SpeedFactor};

/// The original changes the factor whenever an effect comes, by multiplying, but counts it anew by adding when one ends. So
/// it depends on what has happened, and the game has to keep it.
impl SpeedFactor {
    /// With one more effect, of a change in percent. K1 0x004da910 and 0x004da990.
    #[must_use]
    pub fn with(self, change: Change, percent: i32) -> Self {
        let share = match change {
            Change::Increase => share(more(percent)),
            Change::Decrease => 1.0 - share(percent),
        };
        Self::new(self.value() * share)
    }

    /// After an effect has ended, with those that are left. K1 0x004e2490.
    ///
    /// The original forgets here that it has added 100 to every increase, so that one of them is enough for the most speed.
    pub fn of_the_rest(effects: &[Effect]) -> Self {
        Self::new(effects.iter().fold(1.0, |factor, effect| match effect.kind {
            EffectKind::Speed { change: Change::Increase, percent } => factor + share(more(percent)),
            EffectKind::Speed { change: Change::Decrease, percent } => factor - share(percent),
            _ => factor,
        }))
    }
}

/// Up to 99 an increase is a percentage on top, from 100 on it is the whole speed.
fn more(percent: i32) -> i32 {
    if percent < 100 { percent + 100 } else { percent }
}

fn share(percent: i32) -> f32 {
    percent as f32 * 0.01
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn effects_multiply_when_they_come_and_add_up_when_one_goes() {
        let normal = SpeedFactor::default();
        let slow = normal.with(Change::Decrease, 50);
        assert_eq!((slow.value(), slow.with(Change::Decrease, 50).value()), (0.5, 0.25));
        assert_eq!(slow.with(Change::Increase, 50).value(), 0.75);
        assert_eq!([100, 150].map(|percent| normal.with(Change::Increase, percent).value()), [1.0, 1.5]);
        assert_eq!(normal.with(Change::Increase, 99).value(), 1.5, "the most there is");
        let effect =
            |change, percent| Effect { kind: EffectKind::Speed { change, percent }, source: Source::default() };
        let rest = [effect(Change::Decrease, 25), effect(Change::Decrease, 25)];
        assert_eq!(SpeedFactor::of_the_rest(&rest).value(), 0.5);
        assert_eq!(SpeedFactor::of_the_rest(&[effect(Change::Increase, 10)]).value(), 1.5, "1 and 110 percent");
    }
}
