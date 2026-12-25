use crate::{Encoder, Reflect};

/// Odd constants with evenly spread bits, from the digits of pi.
const KEYS: [u64; 3] = [0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7345, 0xa409_3822_299f_31d1];

/// A number that stands for a value: equal for equal values, on every machine and in every build with the same types.
///
/// Fields that are rebuilt on loading don't count. A replay stores it to find the first step that went another way.
pub fn hash<T: Reflect>(value: &T) -> u64 {
    let mut out = Encoder::new();
    value.encode(&mut out);
    out.hash()
}

impl Encoder {
    /// The [`hash`] of everything collected so far.
    pub fn hash(&self) -> u64 {
        let bytes = self.as_bytes();
        let word = |bytes: &[u8]| {
            let mut word = [0; 8];
            word[..bytes.len()].copy_from_slice(bytes);
            u64::from_le_bytes(word)
        };
        let mut hash = KEYS[2];
        let (blocks, rest) = bytes.as_chunks::<16>();
        for block in blocks {
            let (low, high) = block.split_at(8);
            hash = mix(word(low) ^ KEYS[0], word(high) ^ hash);
        }
        let (low, high) = rest.split_at(rest.len().min(8));
        hash = mix(word(low) ^ KEYS[0], word(high) ^ hash);
        mix(hash ^ KEYS[1], bytes.len() as u64 ^ KEYS[2])
    }
}

/// Multiplies to 128 bits and folds the halves together, so that every bit of both numbers reaches the result.
fn mix(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    product as u64 ^ (product >> 64) as u64
}
