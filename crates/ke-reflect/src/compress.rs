use crate::{DecodeError, Decoder, Encoder};

/// The shortest repetition worth a reference, which takes three bytes.
const SHORTEST: usize = 4;
/// How far back a reference can reach.
const REACH: usize = u16::MAX as usize;
/// Lengths up to this one fit into half a byte together with their neighbour.
const SHORT: usize = 14;
/// No document is larger than this when it is unpacked.
const LARGEST: usize = 1 << 30;

/// Replaces what repeats by a reference to where it stood before. Names and defaults repeat a lot in a saved game.
///
/// The result is a row of pieces: a byte with two short lengths, longer lengths, new bytes, and how far back the
/// repeated bytes start.
pub(crate) fn compress(bytes: &[u8]) -> Vec<u8> {
    let mut out = Encoder::new();
    out.count(bytes.len());
    // Where the last four bytes with the same number were seen, plus one.
    let mut seen = vec![0_u32; 1 << 14];
    let (mut position, mut written) = (0, 0);
    while let Some(next) = bytes[position..].first_chunk::<SHORTEST>() {
        let slot = u32::from_le_bytes(*next).wrapping_mul(0x9e37_79b1) >> (u32::BITS - 14);
        let start = std::mem::replace(&mut seen[slot as usize], position as u32 + 1) as usize;
        let is_same = start > 0 && position + 1 - start <= REACH && bytes[start - 1..].starts_with(next);
        if !is_same {
            position += 1;
            continue;
        }
        let start = start - 1;
        let length = bytes[start..].iter().zip(&bytes[position..]).take_while(|(before, now)| before == now).count();
        add_piece(&mut out, &bytes[written..position], length - SHORTEST);
        out.bytes(&((position - start) as u16).to_le_bytes());
        position += length;
        written = position;
    }
    if written < bytes.len() {
        add_piece(&mut out, &bytes[written..], 0);
    }
    out.into_bytes()
}

fn add_piece(out: &mut Encoder, new: &[u8], repeated: usize) {
    let short = |length: usize| length.min(SHORT + 1);
    out.byte((short(new.len()) << 4 | short(repeated)) as u8);
    for length in [new.len(), repeated] {
        if length > SHORT {
            out.count(length - SHORT - 1);
        }
    }
    out.bytes(new);
}

/// Gives back what was compressed.
pub(crate) fn expand(bytes: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let mut input = Decoder::new(bytes);
    let too_long = |input: &Decoder<'_>| input.error(input.offset(), "a length doesn't fit");
    let total = usize::try_from(input.unsigned()?).ok().filter(|total| *total <= LARGEST);
    let total = total.ok_or_else(|| too_long(&input))?;
    let mut out: Vec<u8> = Vec::with_capacity(total.min(bytes.len().saturating_mul(16)));
    while out.len() < total {
        let lengths = usize::from(input.byte()?);
        let mut length = |short: usize| -> Result<usize, DecodeError> {
            if short <= SHORT {
                return Ok(short);
            }
            let more = usize::try_from(input.unsigned()?).ok().filter(|more| *more <= total);
            more.map(|more| more + SHORT + 1).ok_or_else(|| too_long(&input))
        };
        let (new, repeated) = (length(lengths >> 4)?, length(lengths & 0xf)? + SHORTEST);
        out.extend_from_slice(input.bytes(new)?);
        if out.len() >= total {
            break;
        }
        let distance = usize::from(u16::from_le_bytes(input.array()?));
        let start = out.len().checked_sub(distance).filter(|_| distance > 0 && repeated <= total - out.len());
        let start = start.ok_or_else(|| input.error(input.offset(), "a reference leads out of the text"))?;
        // The repeated bytes may reach into those that are being added.
        for position in start..start + repeated {
            out.push(out[position]);
        }
    }
    if out.len() == total && input.remaining() == 0 { Ok(out) } else { Err(too_long(&input)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes without a pattern, the same in every run.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 1_u32;
        let next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        std::iter::repeat_with(next).take(length).collect()
    }

    #[test]
    fn everything_comes_back() {
        let words = b"k_def_spawn01 k_def_heartbt01 k_def_spawn01 \0\0\0\0\0\0 k_def_heartbt02".repeat(30);
        let far = [noise(300), vec![7; 70_000], noise(300)].concat();
        let texts = [vec![], vec![1], vec![0; 4], vec![0; 5], vec![0; 100_000], noise(17), noise(100_000), words, far];
        for text in texts {
            let packed = compress(&text);
            assert_eq!(expand(&packed).as_ref(), Ok(&text), "{} bytes", text.len());
            assert!(packed.len() <= text.len() + text.len() / 128 + 8, "{} became {}", text.len(), packed.len());
        }
        assert!(compress(&[0; 100_000]).len() < 16);
    }

    #[test]
    fn damaged_bytes_neither_panic_nor_fill_the_memory() {
        let packed = compress(&b"one two three one two three, one two three".repeat(3));
        for length in 0..packed.len() {
            assert!(expand(&packed[..length]).is_err(), "cut off after {length} bytes");
        }
        for place in 0..packed.len() {
            for value in [0, 1, 0x0f, 0xf0, 0xff] {
                let mut damaged = packed.clone();
                damaged[place] = value;
                let _ = expand(&damaged);
            }
        }
    }
}
