use std::ops::Add;

use ke_reflect::Reflect;
use ke_script::{Action, hours_to_seconds};

use crate::script::{Ctx, Table};
use crate::world::World;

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
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Clock {
    step: u64,
    now: Time,
    /// The third parts of a millisecond that `now` leaves out: a step lasts 16 and two thirds.
    thirds: u64,
    /// How many minutes an hour of the game has. A day has 24 hours.
    minutes_per_hour: u8,
    paused: bool,
}

/// The time of day, as a clock on the wall shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeOfDay {
    /// 0 to 23.
    pub hour: i32,
    /// 0 up to the minutes that an hour has.
    pub minute: i32,
    /// 0 to 59.
    pub second: i32,
    /// 0 to 999.
    pub millisecond: i32,
}

impl Default for Clock {
    fn default() -> Self {
        Self::starting_at(0, 0)
    }
}

impl Clock {
    /// Steps in a second.
    pub const STEPS_PER_SECOND: u64 = 60;

    /// The clock of a campaign that begins at this hour of the day. An hour of 0 minutes has 5 (K1 0x004adba0).
    pub fn starting_at(hour: u8, minutes_per_hour: u8) -> Self {
        let minutes_per_hour = if minutes_per_hour == 0 { 5 } else { minutes_per_hour };
        let now = Time::from_millis(u64::from(hour) * u64::from(minutes_per_hour) * 60_000);
        Self { step: 0, now, thirds: 0, minutes_per_hour, paused: false }
    }

    /// The time of day (K1 0x004add90).
    pub fn time_of_day(&self) -> TimeOfDay {
        let seconds = self.now.millis() / 1000;
        let (minutes, per_hour) = (seconds / 60, u64::from(self.minutes_per_hour));
        TimeOfDay {
            hour: (minutes / per_hour % 24) as i32,
            minute: (minutes % per_hour) as i32,
            second: (seconds % 60) as i32,
            millisecond: (self.now.millis() % 1000) as i32,
        }
    }

    /// Gives the hours of the day another length, as another module can have it. It stays the same time of the day
    /// (K1 0x004c9050).
    pub(crate) fn set_minutes_per_hour(&mut self, minutes: u8) {
        let TimeOfDay { hour, .. } = self.time_of_day();
        let (day, old) = (24 * u64::from(self.minutes_per_hour) * 60_000, u64::from(self.minutes_per_hour) * 60_000);
        let days = self.now.millis() / day;
        self.minutes_per_hour = if minutes == 0 { 5 } else { minutes };
        let new = u64::from(self.minutes_per_hour) * 60_000;
        self.now = Time::from_millis((days * 24 + hour as u64) * new + self.now.millis() % old);
    }

    /// How much of the hour is over, from 0 to 1.
    pub fn hour_share(&self) -> f32 {
        let hour = u64::from(self.minutes_per_hour) * 60_000;
        (self.now.millis() % hour) as f32 / hour as f32
    }

    /// Jumps forward to a time of day: today's, or tomorrow's when that is over. Negative numbers change nothing
    /// (K1 0x004ae260).
    pub(crate) fn advance_to(&mut self, hour: i32, minute: i32, second: i32, millisecond: i32) {
        let parts = [hour, minute, second, millisecond].map(|part| u64::try_from(part).ok());
        let [Some(hour), Some(minute), Some(second), Some(millisecond)] = parts else { return };
        // Here 60 minutes make an hour, although the clock goes on to the next one much earlier.
        let second = second + millisecond / 1000;
        let minute = minute + second / 60;
        let hour = hour + minute / 60;
        let per_hour = u64::from(self.minutes_per_hour);
        let (days, day) = (hour / 24, 24 * per_hour * 60_000);
        let time = (((hour % 24) * per_hour + minute % 60) * 60 + second % 60) * 1000 + millisecond % 1000;
        let then = Time::from_millis((self.now.millis() / day + days) * day + time);
        self.now = if days == 0 && self.now > then { then + day } else { then };
    }

    /// The time of the step that runs.
    pub fn now(&self) -> Time {
        self.now
    }

    /// The moment so many days after the beginning of the calendar, and so many milliseconds after that day began
    /// (K1 0x004ade40).
    pub(crate) fn moment(&self, [day, millis]: [u32; 2]) -> Time {
        Time::from_millis(u64::from(day) * self.day_length() + u64::from(millis))
    }

    /// The other way round: the day and the millisecond of that day, as effects keep times.
    pub(crate) fn day_and_time(&self, moment: Time) -> [u32; 2] {
        let day = self.day_length();
        [(moment.millis() / day) as u32, (moment.millis() % day) as u32]
    }

    fn day_length(&self) -> u64 {
        24 * 60_000 * u64::from(self.minutes_per_hour)
    }

    /// When the day began.
    pub(crate) fn today(&self) -> Time {
        Time::from_millis(self.now.millis() / self.day_length() * self.day_length())
    }

    /// Goes to another moment, which can be an earlier one.
    pub(crate) fn go_to(&mut self, moment: Time) {
        (self.now, self.thirds) = (moment, 0);
    }

    /// Goes to another moment, as only loading a game does: year, month and day, then hour, minute, second and
    /// millisecond (K1 0x004ae3e0). A month has 28 days, and what doesn't exist counts as June or the first day.
    pub(crate) fn set(&mut self, [year, month, day]: [u32; 3], [hour, minute, second, millisecond]: [u32; 4]) {
        let month = if (1..=12).contains(&month) { month } else { 6 };
        let day = if (1..=28).contains(&day) { day } else { 1 };
        let year = if year > 32_000 { 1340 } else { year };
        let date = year * 336 + (month - 1) * 28 + day - 1;
        let minutes = hour.min(23) * u32::from(self.minutes_per_hour) + minute.min(59);
        let time = (minutes * 60 + second.min(59)) * 1000 + millisecond;
        self.go_to(self.moment([date, time]));
    }

    /// The number of the step that runs.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// Whether the time stands still. Objects have their turns all the same, and what is due without delay happens.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Stops the time or lets it go on, for a screen. There is only one such switch, so whoever turns it last decides: a
    /// script's pause ends when the player closes a container (K1 0x005f2e10).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Jumps ahead, over a movie.
    pub(crate) fn skip(&mut self, millis: u32) {
        self.now = self.now + u64::from(millis);
    }

    /// Lets a step go by in which nothing happens, not even time.
    pub(crate) fn stand_still(&mut self) {
        self.step += 1;
    }

    /// Goes on by one step.
    pub fn advance(&mut self) {
        const THIRDS_PER_STEP: u64 = 3000 / Clock::STEPS_PER_SECOND;
        self.step += 1;
        if self.paused {
            return;
        }
        self.thirds += THIRDS_PER_STEP;
        self.now = self.now + self.thirds / 3;
        self.thirds %= 3;
    }
}

/// The player or a script stops the time or lets it go on. Nobody can stop it while people talk (K1 0x005f2e10).
pub(crate) fn pause(world: &mut World, paused: bool) {
    if !paused || !world.dialogue.is_active() {
        world.clock.set_paused(paused);
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetTimeHour, |ctx: &mut Ctx<'_>| ctx.world.clock.time_of_day().hour);
    table.add(Action::GetTimeMinute, |ctx: &mut Ctx<'_>| ctx.world.clock.time_of_day().minute);
    table.add(Action::GetTimeSecond, |ctx: &mut Ctx<'_>| ctx.world.clock.time_of_day().second);
    table.add(Action::GetTimeMillisecond, |ctx: &mut Ctx<'_>| ctx.world.clock.time_of_day().millisecond);
    table.add(Action::PauseGame, |ctx: &mut Ctx<'_>, paused: bool| pause(ctx.world, paused));
    table.add(Action::HoursToSeconds, |ctx: &mut Ctx<'_>, hours: i32| {
        hours_to_seconds(hours, ctx.world.clock.minutes_per_hour)
    });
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
    fn a_pause_holds_the_time_but_not_the_steps() {
        let mut clock = Clock::default();
        clock.advance();
        clock.set_paused(true);
        for _ in 0..60 {
            clock.advance();
        }
        assert_eq!((clock.now().millis(), clock.step()), (16, 61));
        clock.set_paused(false);
        clock.advance();
        assert_eq!(clock.now().millis(), 33, "it goes on as if nothing had been");
    }

    #[test]
    fn hours_have_as_many_minutes_as_the_module_says() {
        let mut clock = Clock::starting_at(23, 2);
        assert_eq!(clock.now(), Time::from_millis(46 * 60_000));
        for _ in 0..60 * 61 {
            clock.advance();
        }
        assert_eq!(clock.time_of_day(), TimeOfDay { hour: 23, minute: 1, second: 1, millisecond: 0 });
        for _ in 0..60 * 60 {
            clock.advance();
        }
        assert_eq!(clock.time_of_day(), TimeOfDay { hour: 0, minute: 0, second: 1, millisecond: 0 });
        assert_eq!(Clock::starting_at(1, 0).now(), Time::from_millis(5 * 60_000));
    }

    #[test]
    fn the_clock_can_only_be_put_forward() {
        let mut clock = Clock::starting_at(13, 2);
        let mut at = |hour, minute, second, millisecond| {
            clock.advance_to(hour, minute, second, millisecond);
            (clock.now().millis() / 2_880_000, clock.time_of_day().hour, clock.time_of_day().minute, clock.hour_share())
        };
        assert_eq!(at(13, 1, 0, 0), (0, 13, 1, 0.5));
        assert_eq!(at(13, 0, 30, 0), (1, 13, 0, 0.25), "today it is over");
        assert_eq!(at(20, -1, 0, 0), (1, 13, 0, 0.25));
        assert_eq!(at(20, 0, 59, 1000), (1, 20, 1, 0.5));
        assert_eq!(at(47, 60, 0, 0), (3, 0, 0, 0.0), "two days later");
    }

    #[test]
    fn a_later_moment_is_no_time_ago() {
        assert_eq!(Time::from_millis(5).since(Time::from_millis(9)), 0);
        assert_eq!(Time::from_millis(9).since(Time::from_millis(5)), 4);
    }
}
