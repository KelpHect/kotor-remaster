use crate::bits::Bits;
use crate::tables::{CODE_LENGTHS, CODE_WORDS};

/// The longest code word.
const LONGEST: usize = 7;

/// For each code and the next [`LONGEST`] bits: which of the 16 words they start with, and its length above that.
static WORDS: [[u8; 1 << LONGEST]; 16] = {
    let mut table = [[0; 1 << LONGEST]; 16];
    let mut code = 0;
    while code < 16 {
        let mut word = 0;
        while word < 16 {
            let length = CODE_LENGTHS[code][word];
            let mut bits = CODE_WORDS[code][word] as usize;
            while bits < 1 << LONGEST {
                table[code][bits] = length << 4 | word as u8;
                bits += 1 << length;
            }
            word += 1;
        }
        code += 1;
    }
    table
};

/// A code for values from 0 to 15: one of the 16 codes of the format, with the values that its words stand for.
#[derive(Clone, Debug)]
pub(crate) struct Tree {
    words: &'static [u8; 1 << LONGEST],
    values: [u8; 16],
}

impl Tree {
    /// How many bits a value takes at most.
    pub(crate) const LONGEST: u32 = LONGEST as u32;

    /// Reads which code is used, and what its words mean (0x3001bd60).
    pub(crate) fn read(bits: &mut Bits<'_>) -> Self {
        let code = bits.read(4) as usize;
        let mut values = std::array::from_fn(|value| value as u8);
        if code != 0 {
            if bits.flag() {
                list_values(bits, &mut values);
            } else {
                merge_values(bits, &mut values);
            }
        }
        Self { words: &WORDS[code], values }
    }

    /// The next value. [`LONGEST`](Self::LONGEST) bits have to be filled in.
    #[inline(always)]
    pub(crate) fn value(&self, bits: &mut Bits<'_>) -> u8 {
        let word = self.words[bits.peek() as usize % (1 << LONGEST)];
        bits.skip((word >> 4).into());
        self.values[usize::from(word % 16)]
    }
}

impl Default for Tree {
    fn default() -> Self {
        Self { words: &WORDS[0], values: [0; 16] }
    }
}

/// Up to 8 values are named, and the others follow in their order.
fn list_values(bits: &mut Bits<'_>, values: &mut [u8; 16]) {
    let named = bits.read(3) as usize + 1;
    let (named, others) = values.split_at_mut(named);
    let mut left = 0xffff_u32;
    for value in named {
        *value = bits.read(4) as u8;
        left &= !(1 << *value);
    }
    for value in others {
        *value = left.trailing_zeros() as u8;
        left &= left - 1;
    }
}

/// The values from 0 to 15 are merged like in a merge sort, where a bit says from which side the next one comes.
fn merge_values(bits: &mut Bits<'_>, values: &mut [u8; 16]) {
    let rounds = bits.read(2);
    for round in 0..=rounds {
        let size = 1 << round;
        for pair in values.chunks_exact_mut(2 * size) {
            let mut both = [0; 16];
            let both = &mut both[..2 * size];
            both.copy_from_slice(pair);
            let (mut first, mut second) = both.split_at(size);
            for value in pair {
                let from_second = first.is_empty() || (!second.is_empty() && bits.flag());
                let side = if from_second { &mut second } else { &mut first };
                if let Some((next, rest)) = side.split_first() {
                    (*value, *side) = (*next, rest);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::BitWriter;

    /// The values that `order` gives to the words of `code`.
    fn values(code: usize, order: &[(u32, u32)]) -> Vec<u8> {
        let mut stream = BitWriter::default();
        stream.put(code as u32, 4);
        order.iter().for_each(|(value, count)| stream.put(*value, *count));
        for (word, length) in CODE_WORDS[code].iter().zip(CODE_LENGTHS[code]) {
            stream.put((*word).into(), length.into());
        }
        let mut bits = Bits::new(&stream.bytes);
        let tree = Tree::read(&mut bits);
        let values = (0..16).map(|_| {
            bits.fill();
            tree.value(&mut bits)
        });
        let values = values.collect();
        assert!(!bits.is_past_end() && bits.position() > stream.bytes.len() * 8 - 8, "code {code} ends elsewhere");
        values
    }

    #[test]
    fn values_of_a_plain_code_are_its_words() {
        assert_eq!(values(0, &[]), Vec::from_iter(0..16));
    }

    #[test]
    fn named_values_get_the_first_words_of_every_code() {
        // The example of the published description: 4 values are named, and the others follow.
        let order = [(1, 1), (2, 3), (9, 4), (1, 4), (7, 4)];
        for code in 1..16 {
            assert_eq!(values(code, &order), [9, 1, 7, 0, 2, 3, 4, 5, 6, 8, 10, 11, 12, 13, 14, 15], "code {code}");
        }
    }

    #[test]
    fn merged_values_come_from_the_side_that_the_bits_name() {
        let pairs = [(0, 1), (0, 2), (0b0110, 8)];
        assert_eq!(values(5, &pairs), [0, 1, 3, 2, 5, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        // The second side always goes first, in all four rounds.
        let all = [(0, 1), (3, 2), (u32::MAX, 32)];
        assert_eq!(values(5, &all), Vec::from_iter((0..16).rev()));
        // Rounds of single values and of pairs: 0 1 and 2 3 become 0 2 1 3, and so on.
        let two = [(0, 1), (1, 2), (0, 8), (0b010, 3), (0b010, 3), (0b010, 3), (0b010, 3)];
        assert_eq!(values(5, &two), [0, 2, 1, 3, 4, 6, 5, 7, 8, 10, 9, 11, 12, 14, 13, 15]);
    }

    #[test]
    fn a_value_that_is_named_twice_does_no_harm() {
        let order = [(1, 1), (1, 3), (3, 4), (3, 4)];
        assert_eq!(values(2, &order)[..6], [3, 3, 0, 1, 2, 4]);
    }
}
