use std::ops::Add;

use ke_reflect::Reflect;

/// A moment of the game clock, in milliseconds since the campaign began.
///
/// The original keeps a calendar day and the milliseconds within it. One number says the same and compares directly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub struct Time(u64);

impl Time {
    /// The moment `millis` after the beginning.
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the beginning.
    pub const fn millis(self) -> u64 {
        self.0
    }

    /// Milliseconds from `earlier` to this moment, 0 when it lies later.
    pub const fn since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

impl Add<u64> for Time {
    type Output = Self;

    fn add(self, millis: u64) -> Self {
        Self(self.0.saturating_add(millis))
    }
}

/// The game clock. It moves by one step at a time and stands still between steps, however long those take.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Clock {
    step: u64,
    now: Time,
    /// The third parts of a millisecond that `now` leaves out: a step lasts 16 and two thirds.
    thirds: u64,
}

impl Clock {
    /// Steps in a second.
    pub const STEPS_PER_SECOND: u64 = 60;

    /// A clock that hasn't moved yet.
    pub fn starting_at(now: Time) -> Self {
        Self { now, ..Self::default() }
    }

    /// The time of the step that runs.
    pub fn now(&self) -> Time {
        self.now
    }

    /// The number of the step that runs.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// Goes on by one step.
    pub fn advance(&mut self) {
        const THIRDS_PER_STEP: u64 = 3000 / Clock::STEPS_PER_SECOND;
        self.step += 1;
        self.thirds += THIRDS_PER_STEP;
        self.now = self.now + self.thirds / 3;
        self.thirds %= 3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixty_steps_last_exactly_a_second() {
        let mut clock = Clock::default();
        let times: Vec<u64> = (0..3)
            .map(|_| {
                clock.advance();
                clock.now().millis()
            })
            .collect();
        assert_eq!(times, [16, 33, 50]);
        for _ in 3..60 * 7 {
            clock.advance();
        }
        assert_eq!((clock.now(), clock.step()), (Time::from_millis(7000), 420));
    }

    #[test]
    fn a_later_moment_is_no_time_ago() {
        assert_eq!(Time::from_millis(5).since(Time::from_millis(9)), 0);
        assert_eq!(Time::from_millis(9).since(Time::from_millis(5)), 4);
    }
}
