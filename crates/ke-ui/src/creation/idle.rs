use ke_frame::{FigureView, StageClip};

/// What a figure does while the player looks at it: it stands about, and now and then it moves.
#[derive(Debug)]
pub(super) struct Idle {
    habits: &'static Habits,
    /// How it stands.
    stand: &'static str,
    /// How it moved last.
    gesture: Option<&'static str>,
    /// For how long the two have been going on.
    seconds: f32,
    /// How long until it moves again.
    wait: f32,
    chance: Chance,
}

/// The clips of a figure.
#[derive(Debug)]
pub(super) struct Habits {
    stands: &'static [&'static str],
    gestures: &'static [&'static str],
    /// How many seconds there are between two gestures at least and at most.
    waits: [f32; 2],
}

/// A figure on the first page and on the main page (K1 0x0060f7c0).
pub(super) const STANDING: Habits = Habits {
    stands: &["pause1", "pause2"],
    gestures: &["greeting", "hturnl", "hturnr", "pausebrd", "pausesh", "pause3"],
    waits: [10.0, 30.0],
};

/// One for which the player chooses a face (K1 0x006f8c60).
pub(super) const POSING: Habits = Habits { stands: &["pause1"], gestures: &["pause2", "listen"], waits: [1.0, 4.0] };

impl Idle {
    /// A figure that has been standing there for a while. Those that look different don't move alike.
    pub(super) fn new(habits: &'static Habits, figure: &FigureView) -> Self {
        let names = figure.attachments.iter().map(|attachment| attachment.model).chain([figure.model]);
        let letters = names.flat_map(|name| name.as_str().bytes().collect::<Vec<_>>());
        let mut chance = Chance(letters.fold(0, |seed: u32, letter| seed.wrapping_mul(31).wrapping_add(letter.into())));
        let stand = chance.one_of(habits.stands);
        let seconds = chance.between([0.0, 10.0]);
        Self { habits, stand, gesture: None, seconds, wait: chance.between(habits.waits), chance }
    }

    /// Lets time pass.
    pub(super) fn advance(&mut self, seconds: f32) {
        self.seconds += seconds;
        self.wait -= seconds;
        if self.wait <= 0.0 {
            self.stand = self.chance.one_of(self.habits.stands);
            self.gesture = Some(self.chance.one_of(self.habits.gestures));
            self.seconds = 0.0;
            self.wait = self.chance.between(self.habits.waits);
        }
    }

    /// Lets it stand still, as after a change of its looks.
    pub(super) fn rest(&mut self) {
        (self.gesture, self.seconds) = (None, 0.0);
    }

    /// The clips that play now.
    pub(super) fn clips(&self) -> Vec<StageClip> {
        let clip =
            |name: &str, follows| StageClip { name: name.into(), seconds: self.seconds, looping: follows, follows };
        match self.gesture {
            Some(gesture) => vec![clip(gesture, false), clip(self.stand, true)],
            None => vec![StageClip { looping: true, ..clip(self.stand, false) }],
        }
    }
}

/// Numbers for what nobody has to foresee: only the picture depends on them.
#[derive(Debug)]
struct Chance(u32);

impl Chance {
    /// From 0 to 1.
    fn part(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.0 >> 16 & 0x7fff) as f32 / 32768.0
    }

    fn between(&mut self, [low, high]: [f32; 2]) -> f32 {
        low + (high - low) * self.part()
    }

    fn one_of(&mut self, names: &[&'static str]) -> &'static str {
        names[(self.part() * names.len() as f32) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_moves_now_and_then_and_stands_again() {
        let mut idle = Idle::new(&POSING, &FigureView::default());
        assert_eq!((idle.clips().len(), idle.clips()[0].looping), (1, true));
        let mut gestures = Vec::new();
        for _ in 0..600 {
            idle.advance(0.1);
            if let [gesture, stand] = &idle.clips()[..]
                && gesture.seconds == 0.0
            {
                assert_eq!((stand.name.as_str(), stand.looping, stand.follows), ("pause1", true, true));
                gestures.push(gesture.name.clone());
            }
        }
        assert!((15..=60).contains(&gestures.len()), "once in one to four seconds: {gestures:?}");
        assert!(POSING.gestures.iter().all(|name| gestures.iter().any(|gesture| gesture == name)));
        idle.rest();
        assert_eq!(idle.clips().len(), 1);
    }
}
