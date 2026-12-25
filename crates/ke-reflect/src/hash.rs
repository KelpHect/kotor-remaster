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
        hash_bytes(self.as_bytes())
    }
}

/// The [`hash`] of bytes as they are. It finds damage; somebody who wants to can find other bytes with the same number.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let (blocks, rest) = bytes.as_chunks::<16>();
    let mut last = [0; 16];
    last[..rest.len()].copy_from_slice(rest);
    let mut hash = KEYS[2];
    for block in blocks.iter().chain([&last]) {
        let block = u128::from_le_bytes(*block);
        hash = mix(block as u64 ^ KEYS[0], (block >> 64) as u64 ^ hash);
    }
    mix(hash ^ KEYS[1], bytes.len() as u64 ^ KEYS[2])
}

/// Multiplies to 128 bits and folds the halves together, so that every bit of both numbers reaches the result.
fn mix(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    product as u64 ^ (product >> 64) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_hashes_stay_valid() {
        // Replays hold such numbers, and documents end with one.
        let hashes = [hash(&()), hash(&1_u8), hash(&[7_u8; 40])];
        assert_eq!(hashes, [17_066_899_266_990_634_907, 8_380_247_308_921_157_819, 10_650_764_594_698_460_342]);
    }
}
