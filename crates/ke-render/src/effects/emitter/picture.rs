use ke_formats::model::EmitterFlags;

use super::EmitterValues;
use crate::effects::random::Random;

/// Which picture of the texture a particle or a point of a bolt shows, and since when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::effects) struct Picture {
    /// The place in the texture, row by row from the top.
    pub(in crate::effects) number: i32,
    /// The age at the last change. Those that started with a random picture count from here.
    changed: f32,
    /// The time that all pictures before this one take. The others count from here.
    shown: f32,
}

impl Picture {
    /// The first one of the range, or any one of it (K1 0x004921d0, 0x0048dcf0).
    pub(in crate::effects) fn first(values: &EmitterValues, flags: EmitterFlags, random: &mut Random) -> Self {
        let mut picture = Self::at(values.first_picture as i32);
        picture.choose(values, flags, random);
        picture
    }

    pub(super) fn at(number: i32) -> Self {
        Self { number, ..Self::default() }
    }

    /// Takes a random picture of the range, if the emitter wants that.
    fn choose(&mut self, values: &EmitterValues, flags: EmitterFlags, random: &mut Random) {
        let count = ((values.last_picture - values.first_picture) as i32).saturating_add(1).saturating_abs();
        if flags.contains(EmitterFlags::RANDOM) && count != 0 {
            self.number = (random.below(count) as f32 + values.first_picture) as i32;
        }
    }

    /// Goes on to the picture for this age (K1 0x0048e460, K2 0x004f3330).
    ///
    /// Those that started with a random picture begin again after the last one, the others stop there. Four odd things are
    /// the original's: pictures of a range that doesn't start at 0 wait as long as those before them would take, a range
    /// that runs backwards shows only its first picture unless the start is random, particles that live forever go back to
    /// age 0 at each change, and with that they need longer and longer for the next one.
    pub(in crate::effects) fn turn(
        &mut self,
        age: &mut f32,
        values: &EmitterValues,
        flags: EmitterFlags,
        random: &mut Random,
    ) {
        let (first, last) = (values.first_picture, values.last_picture);
        if values.pictures_per_second <= 0.0 || first == last {
            return;
        }
        let time = 1.0 / values.pictures_per_second;
        let wraps = flags.contains(EmitterFlags::RANDOM);
        let passed = *age - if wraps { self.changed } else { self.shown };
        if passed < time || passed.is_nan() {
            return;
        }
        // 64 bits, because a broken file can have any numbers.
        let [start, end, span] = [first, last, last - first].map(|number| number.round_ties_even() as i32 as i64);
        let (count, steps) = (span.abs() + 1, (passed / time).floor() as i32 as i64);
        let number = i64::from(self.number);
        let number = if flags.contains(EmitterFlags::RANDOM_ORDER) {
            random.below(count as i32).into()
        } else if first < last {
            let next = number + steps;
            if wraps && next > end { start + (next - start) % count } else { next.min(end) }
        } else {
            let next = number - steps;
            if !wraps {
                next.max(start)
            } else if next < end {
                start - (start - next) % count
            } else {
                next
            }
        };
        self.number = number as i32;
        if !wraps {
            self.shown = self.number as f32 * time;
        } else if !flags.contains(EmitterFlags::RANDOM_ORDER) {
            self.shown += if first < last { steps as f32 * time } else { steps as f32 * -time };
        }
        if values.life < 0.0 {
            (self.changed, *age) = (0.0, 0.0);
        } else {
            self.changed = *age;
        }
    }

    /// How much of the time of this picture is over, from 0 to 1.
    pub(super) fn progress(&self, age: f32, values: &EmitterValues) -> f32 {
        (age - self.shown) * values.pictures_per_second
    }

    /// Starts to count again when the picture has changed in the step before. The points of a bolt do this
    /// (K1 0x00498b80).
    pub(in crate::effects) fn restart(&mut self, age: &mut f32) {
        if *age == self.changed {
            (self.changed, self.shown, *age) = (0.0, 0.0, 0.0);
        }
    }
}
