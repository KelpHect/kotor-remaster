//! What rooms add to the sounds in them.

mod plain;
mod rich;

use plain::Plain;
use rich::Rich;

use crate::mixer::RATE;

/// How rooms echo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Echoes {
    /// As the original does it without special hardware. In K2 no room has an echo.
    #[default]
    Original,
    /// As a sound card with EAX does it, in both games.
    Rich,
}

/// The echo of the room the listener is in. Its parts exist all the time, so that a change allocates nothing.
#[derive(Debug)]
pub(crate) struct Echo {
    plain: Tail<Plain>,
    /// The present room and the one before, whose echo dies away.
    rich: [Tail<Rich>; 2],
    source: Source,
    room: u8,
}

/// Which of the echoes hears the sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Nobody,
    Plain,
    Rich(usize),
}

/// A way to make an echo from a sound.
trait Room {
    /// What reaches the ears with the next frame of the sound.
    fn next(&mut self, input: f32) -> [f32; 2];

    /// After how many frames without a sound nothing is left of it.
    fn length(&self) -> u32;
}

/// An echo that rests when there is nothing left of it.
#[derive(Debug)]
struct Tail<R> {
    room: R,
    /// Frames until it can rest.
    left: u32,
}

impl<R: Room> Tail<R> {
    fn new(room: R) -> Self {
        Self { room, left: 0 }
    }

    fn mix(&mut self, input: Option<&[f32]>, out: &mut [[f32; 2]]) {
        if input.is_some_and(|input| input.iter().any(|sample| *sample != 0.0)) {
            self.left = self.room.length();
        }
        if self.left == 0 {
            return;
        }
        self.left = self.left.saturating_sub(out.len() as u32);
        for (index, out) in out.iter_mut().enumerate() {
            let [left, right] = self.room.next(input.map_or(0.0, |input| input[index]));
            *out = [out[0] + left, out[1] + right];
        }
    }
}

impl Echo {
    pub fn new() -> Self {
        let rich = || Tail::new(Rich::new());
        Self { plain: Tail::new(Plain::new()), rich: [rich(), rich()], source: Source::Nobody, room: 0 }
    }

    /// Goes to a room: a row of `soundeax.2da` from 1 to 22, or 0 for no echo.
    pub fn enter(&mut self, room: u8, echoes: Echoes) {
        let source = match echoes {
            _ if room == 0 => Source::Nobody,
            Echoes::Original => Source::Plain,
            Echoes::Rich if room == self.room && matches!(self.source, Source::Rich(_)) => return,
            Echoes::Rich => Source::Rich(usize::from(self.source == Source::Rich(0))),
        };
        self.room = room;
        match source {
            Source::Nobody => {}
            // The original changes the echo while it is heard.
            Source::Plain => self.plain.room.enter(room),
            Source::Rich(index) => {
                self.rich[index].room.enter(room);
                self.rich[index].left = 0;
            }
        }
        self.source = source;
    }

    /// Adds the echo of a sound to `out`, and what is left of earlier ones.
    pub fn mix(&mut self, input: &[f32], out: &mut [[f32; 2]]) {
        self.plain.mix((self.source == Source::Plain).then_some(input), out);
        for (index, rich) in self.rich.iter_mut().enumerate() {
            rich.mix((self.source == Source::Rich(index)).then_some(input), out);
        }
    }
}

/// The last samples of a sound, for two thirds of a second. The mountains need more than half of that.
#[derive(Debug)]
struct Delay {
    samples: Box<[f32]>,
    place: usize,
}

impl Delay {
    const SIZE: usize = 1 << 15;

    fn new() -> Self {
        Self { samples: vec![0.0; Self::SIZE].into(), place: 0 }
    }

    fn clear(&mut self) {
        self.samples.fill(0.0);
    }

    fn push(&mut self, sample: f32) {
        self.place = (self.place + 1) % Self::SIZE;
        self.samples[self.place] = sample;
    }

    /// The sample of this many frames ago.
    fn get(&self, frames: usize) -> f32 {
        self.samples[(self.place + Self::SIZE - frames) % Self::SIZE]
    }
}

/// A sample on its way in a circle. What is far too soft to hear becomes 0, because the processor is slow with numbers that
/// are almost 0.
fn settle(sample: f32) -> f32 {
    if sample.abs() < 1e-15 { 0.0 } else { sample }
}

/// How many frames this time lasts.
fn frames(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a room makes of a single click.
    pub(super) fn answer(room: &mut impl Room, seconds: f32) -> Vec<[f32; 2]> {
        (0..frames(seconds)).map(|time| room.next(if time == 0 { 1.0 } else { 0.0 })).collect()
    }

    /// How many seconds it takes until a thousandth of the height is left, from the slope over a part of the answer.
    pub(super) fn decay(answer: &[[f32; 2]], from: f32, to: f32) -> f32 {
        let energy = |start: f32| -> f64 {
            answer[frames(start)..frames(start + 0.1)].iter().map(|[left, _]| f64::from(*left).powi(2)).sum()
        };
        let fall = 10.0 * (energy(from) / energy(to)).log10();
        60.0 * (to - from) / fall as f32
    }

    #[test]
    fn an_echo_rests_when_it_is_over_and_changes_nothing_until_then() {
        for echoes in [Echoes::Original, Echoes::Rich] {
            let mut echo = Echo::new();
            let mut out = vec![[0.0; 2]; 4800];
            echo.mix(&[1.0; 4800], &mut out);
            assert!(out.iter().all(|frame| *frame == [0.0; 2]), "no room, no echo");
            echo.enter(2, echoes);
            echo.mix(&[1.0; 4800], &mut out);
            assert!(out.iter().any(|frame| frame[0] != 0.0 && frame[0] != frame[1]));
            // Leaving the room lets its echo die away.
            echo.enter(0, echoes);
            let mut heard = 0;
            loop {
                out.fill([0.0; 2]);
                echo.mix(&[1.0; 4800], &mut out);
                if out.iter().all(|frame| *frame == [0.0; 2]) {
                    break;
                }
                heard += 1;
            }
            assert!((4..30).contains(&heard), "it was heard for {heard} tenths of a second");
        }
    }

    #[test]
    fn blocks_of_any_size_give_the_same() {
        let sound: Vec<f32> = (0..9000).map(|time| ((time * time) % 97) as f32 / 97.0 - 0.5).collect();
        let render = |size: usize, echoes| {
            let mut echo = Echo::new();
            echo.enter(5, echoes);
            let mut out = vec![[0.0; 2]; sound.len()];
            for (input, out) in sound.chunks(size).zip(out.chunks_mut(size)) {
                echo.mix(input, out);
            }
            out
        };
        for echoes in [Echoes::Original, Echoes::Rich] {
            assert_eq!(render(1000, echoes), render(256, echoes));
        }
    }
}
