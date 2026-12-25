use ke_reflect::Reflect;

/// A stream of random numbers with the original's generator and range.
///
/// The original draws everything from one stream of the C runtime, so any draw changes all later ones.
/// Here every part of the game has a stream of its own, and a new draw in one leaves the others as they were.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Random {
    state: u32,
}

impl Random {
    /// The stream that starts at `seed`.
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// The next number, from 0 to 32767.
    pub fn draw(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7fff) as i32
    }

    /// A number from 0 to `limit - 1`, or 0 when the limit isn't positive. Like the original it takes the remainder of
    /// one draw, so a limit above 32768 is never reached.
    pub fn below(&mut self, limit: i32) -> i32 {
        if limit <= 0 { 0 } else { self.draw() % limit }
    }
}

/// The streams of the parts of the game.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Streams {
    /// Dice and choices of scripts.
    pub scripts: Random,
    /// When creatures think: the spread of heartbeats and looks around.
    pub turns: Random,
    /// Stealth and awareness rolls.
    pub senses: Random,
}

impl Streams {
    /// The streams of a campaign that starts with `seed`.
    pub fn new(seed: u32) -> Self {
        // One generator hands out the starting points, so that streams of neighbouring seeds don't run alike.
        let mut seeds = Random::new(seed);
        let mut next = || Random::new((seeds.draw() as u32) << 15 | seeds.draw() as u32);
        Self { scripts: next(), turns: next(), senses: next() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first numbers of the Microsoft C runtime for the seed 1.
    #[test]
    fn draws_what_the_original_would() {
        let mut random = Random::new(1);
        assert_eq!([(); 5].map(|()| random.draw()), [41, 18467, 6334, 26500, 19169]);
    }

    #[test]
    fn stays_below_the_limit() {
        let mut random = Random::new(7);
        assert!((0..1000).all(|_| (0..6).contains(&random.below(6))));
        assert_eq!((random.below(0), random.below(-3)), (0, 0));
    }

    #[test]
    fn streams_differ_from_each_other_and_repeat() {
        let streams = Streams::new(5);
        assert_eq!(streams, Streams::new(5));
        assert_ne!(streams.scripts, streams.turns);
        assert_ne!(streams, Streams::new(6));
    }
}
