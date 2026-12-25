use ke_formats::Game;
use ke_reflect::Reflect;

/// The variables that scripts keep on an object: switches and small numbers.
///
/// There is room for the 160 switches and 32 numbers of K2 (0x005e9210, 0x005e9310). K1 has 96 and 8 (0x0059b000,
/// 0x0059b0b0), so its actions pass over the others.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Locals {
    switches: [u32; 5],
    numbers: [u8; 32],
}

impl Locals {
    /// The switches in words of 32 and the numbers, as many as the game has.
    pub(crate) fn parts(&self, game: Game) -> (&[u32], &[u8]) {
        match game {
            Game::K1 => (&self.switches[..3], &self.numbers[..8]),
            Game::K2 => (&self.switches, &self.numbers),
        }
    }

    /// The variables with these switches, 32 in a word, and these numbers. What there is no room for is left out.
    pub(crate) fn from_parts(switches: impl Iterator<Item = u32>, numbers: impl Iterator<Item = u8>) -> Self {
        let mut locals = Self::default();
        locals.switches.iter_mut().zip(switches).for_each(|(slot, word)| *slot = word);
        locals.numbers.iter_mut().zip(numbers).for_each(|(slot, number)| *slot = number);
        locals
    }

    /// The switch as scripts read it: 0 when it is off or doesn't exist, otherwise **its bit**, not 1. Switch 5 reads as
    /// 32, so a script that compares it with `TRUE` finds it off (K1 0x0059b000).
    pub fn switch(&self, index: i32) -> i32 {
        let Some(word) = Self::word(index) else { return 0 };
        (self.switches[word] & 1 << (index & 31)) as i32
    }

    /// Turns a switch on or off. Nothing happens when it doesn't exist.
    pub fn set_switch(&mut self, index: i32, on: bool) {
        let Some(word) = Self::word(index) else { return };
        let bit = 1 << (index & 31);
        if on {
            self.switches[word] |= bit;
        } else {
            self.switches[word] &= !bit;
        }
    }

    /// The number, or 0 when it doesn't exist. A negative number reads back as 256 more: the original stores a byte and
    /// reads it without a sign (K1 0x0053b760).
    pub fn number(&self, index: i32) -> i32 {
        usize::try_from(index).ok().and_then(|index| self.numbers.get(index)).map_or(0, |number| i32::from(*number))
    }

    /// Sets a number. Nothing happens when it doesn't exist or the value doesn't fit into -128 to 127 (K1 0x00543130).
    pub fn set_number(&mut self, index: i32, value: i32) {
        let slot = usize::try_from(index).ok().and_then(|index| self.numbers.get_mut(index));
        if let (Some(slot), Ok(value)) = (slot, i8::try_from(value)) {
            *slot = value as u8;
        }
    }

    fn word(index: i32) -> Option<usize> {
        usize::try_from(index).ok().map(|index| index / 32).filter(|word| *word < 5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_reads_as_its_bit() {
        let mut locals = Locals::default();
        for index in [0, 5, 31, 32, 159] {
            locals.set_switch(index, true);
        }
        assert_eq!([0, 5, 6, 32, 159].map(|i| locals.switch(i)), [1, 32, 0, 1, i32::MIN]);
        locals.set_switch(5, false);
        assert_eq!((locals.switch(5), locals.switch(0)), (0, 1));
    }

    #[test]
    fn numbers_lose_their_sign_and_large_values_are_ignored() {
        let mut locals = Locals::default();
        locals.set_number(3, -1);
        locals.set_number(4, 7);
        locals.set_number(4, 200);
        assert_eq!((locals.number(3), locals.number(4)), (255, 7));
    }

    #[test]
    fn variables_that_do_not_exist_are_zero() {
        let mut locals = Locals::default();
        locals.set_switch(160, true);
        locals.set_switch(-1, true);
        locals.set_number(32, 5);
        locals.set_number(-1, 5);
        assert_eq!(locals, Locals::default());
        assert_eq!((locals.switch(160), locals.switch(-1), locals.number(32), locals.number(-1)), (0, 0, 0, 0));
    }
}
