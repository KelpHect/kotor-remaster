use ke_reflect::Reflect;
pub(crate) use ke_script::Random;

/// The streams of random numbers of the parts of the game.
///
/// The original draws everything from one stream of its C library, so any draw changes all later ones. Here a new draw in
/// one part leaves the others as they were.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Streams {
    /// Dice and choices of scripts.
    pub scripts: Random,
    /// When creatures think: the spread of heartbeats and looks around.
    pub turns: Random,
    /// Stealth and awareness rolls.
    pub senses: Random,
    /// Attacks, damage and saving throws.
    pub combat: Random,
    /// What creatures do while they stand about.
    pub motions: Random,
    /// What happens to a place: the creatures of encounters, the weather.
    pub places: Random,
    /// Cards, and shots at turrets.
    pub minigames: Random,
    /// Powers and what they do.
    pub effects: Random,
    /// The faces and names that the game proposes for a new character.
    pub creation: Random,
}

impl Streams {
    /// The streams of a campaign that starts with `seed`.
    pub fn new(seed: u32) -> Self {
        // One generator hands out the starting points, so that streams of neighbouring seeds don't run alike.
        let mut seeds = Random::new(seed);
        let mut next = || Random::new((seeds.draw() as u32) << 15 | seeds.draw() as u32);
        let [scripts, turns, senses, combat, motions, places, minigames, effects, creation] = [(); 9].map(|()| next());
        Self { scripts, turns, senses, combat, motions, places, minigames, effects, creation }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_differ_from_each_other_and_repeat() {
        let streams = Streams::new(5);
        assert_eq!(streams, Streams::new(5));
        assert_ne!(streams.scripts, streams.turns);
        assert_ne!(streams, Streams::new(6));
    }
}
