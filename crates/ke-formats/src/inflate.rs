//! Unpacks bytes that were packed with Deflate (RFC 1951), as PNG files have them.

use crate::{FormatError, Reader, Result};

/// The longest code of a letter in bits.
const MOST_BITS: usize = 15;

/// Unpacks a zlib stream (RFC 1950) that has `length` bytes in the end. What it says about itself has to fit; its check
/// number isn't looked at.
pub(crate) fn unzip(format: &'static str, packed: &[u8], start: usize, length: usize) -> Result<Vec<u8>> {
    let mut head = Reader::part(format, packed, start);
    let [method, flags] = head.array()?;
    let is_zlib = method & 0x0f == 8 && u16::from_be_bytes([method, flags]).is_multiple_of(31) && flags & 0x20 == 0;
    if !is_zlib {
        return Err(Reader::part(format, packed, start).error("the packed bytes are no zlib stream"));
    }
    let mut bits = Bits { reader: head, buffer: 0, count: 0 };
    let mut out = Vec::new();
    loop {
        let is_last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => bits.stored(&mut out, length)?,
            1 => bits.packed(&Codes::fixed(), &mut out, length)?,
            2 => {
                let codes = bits.codes()?;
                bits.packed(&codes, &mut out, length)?;
            }
            _ => return Err(bits.error("a packed block of an unknown kind")),
        }
        if is_last {
            break;
        }
    }
    if out.len() == length { Ok(out) } else { Err(bits.error(format!("{} bytes unpacked, not {length}", out.len()))) }
}

/// Reads bits, the lowest of each byte first.
struct Bits<'a> {
    reader: Reader<'a>,
    buffer: u32,
    count: u32,
}

/// The codes of a block: those of bytes and lengths, and those of distances.
struct Codes {
    letters: Code,
    distances: Code,
}

/// Which letter a row of bits stands for. Codes of one length are numbers that follow each other.
struct Code {
    /// How many letters have a code of each length.
    counts: [u16; MOST_BITS + 1],
    /// The letters in the order of their codes.
    letters: Vec<u16>,
}

impl Code {
    /// From the length of each letter's code, 0 for a letter that isn't used. `None` when there are more than fit.
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0; MOST_BITS + 1];
        lengths.iter().for_each(|length| counts[usize::from(*length)] += 1);
        counts[0] = 0;
        let mut free = 1_i32;
        let mut starts = [0; MOST_BITS + 2];
        for length in 1..=MOST_BITS {
            free = free * 2 - i32::from(counts[length]);
            if free < 0 {
                return None;
            }
            starts[length + 1] = starts[length] + counts[length];
        }
        let mut letters = vec![0; usize::from(starts[MOST_BITS + 1])];
        for (letter, length) in lengths.iter().enumerate().filter(|(_, length)| **length > 0) {
            let place = &mut starts[usize::from(*length)];
            letters[usize::from(*place)] = letter as u16;
            *place += 1;
        }
        Some(Self { counts, letters })
    }
}

impl Codes {
    fn fixed() -> Self {
        let lengths = [vec![8; 144], vec![9; 112], vec![7; 24], vec![8; 8]].concat();
        let code = |lengths: &[u8]| Code::new(lengths).expect("the codes of the standard fit");
        Self { letters: code(&lengths), distances: code(&[5; 30]) }
    }
}

impl Bits<'_> {
    fn error(&self, problem: impl Into<std::borrow::Cow<'static, str>>) -> FormatError {
        self.reader.error(problem)
    }

    fn take(&mut self, count: u32) -> Result<u32> {
        while self.count < count {
            self.buffer |= u32::from(self.reader.u8()?) << self.count;
            self.count += 8;
        }
        let bits = self.buffer & ((1 << count) - 1);
        self.buffer >>= count;
        self.count -= count;
        Ok(bits)
    }

    fn letter(&mut self, code: &Code) -> Result<u16> {
        let (mut bits, mut first, mut index) = (0_u32, 0_u32, 0_u32);
        for count in code.counts[1..].iter().map(|count| u32::from(*count)) {
            bits |= self.take(1)?;
            if bits < first + count {
                return Ok(code.letters[(index + bits - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            bits <<= 1;
        }
        Err(self.error("a code that stands for nothing"))
    }

    /// Bytes that aren't packed.
    fn stored(&mut self, out: &mut Vec<u8>, most: usize) -> Result<()> {
        // They start at a whole byte, and no more than one was read ahead.
        (self.buffer, self.count) = (0, 0);
        let (length, check) = (self.reader.u16()?, self.reader.u16()?);
        if length != !check {
            return Err(self.error("a block with a wrong length"));
        }
        let bytes = self.reader.bytes(usize::from(length))?;
        self.room(out, bytes.len(), most)?;
        out.extend_from_slice(bytes);
        Ok(())
    }

    fn room(&self, out: &[u8], more: usize, most: usize) -> Result<()> {
        if out.len() + more > most { Err(self.error(format!("more than {most} bytes come out"))) } else { Ok(()) }
    }

    /// The codes that a block brings along.
    fn codes(&mut self) -> Result<Codes> {
        const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
        let (letters, distances) = (self.take(5)? as usize + 257, self.take(5)? as usize + 1);
        let count = self.take(4)? as usize + 4;
        let mut lengths = [0; 19];
        for place in &ORDER[..count] {
            lengths[*place] = self.take(3)? as u8;
        }
        let wrong = "the codes of a block don't fit together";
        let code = Code::new(&lengths).ok_or_else(|| self.error(wrong))?;
        let mut lengths = Vec::with_capacity(letters + distances);
        while lengths.len() < letters + distances {
            let (length, times) = match self.letter(&code)? {
                16 => (*lengths.last().ok_or_else(|| self.error(wrong))?, self.take(2)? + 3),
                17 => (0, self.take(3)? + 3),
                18 => (0, self.take(7)? + 11),
                length => (length as u8, 1),
            };
            lengths.extend(std::iter::repeat_n(length, times as usize));
        }
        if lengths.len() > letters + distances {
            return Err(self.error(wrong));
        }
        let distances = lengths.split_off(letters);
        let codes = Code::new(&lengths).zip(Code::new(&distances));
        let (letters, distances) = codes.ok_or_else(|| self.error(wrong))?;
        Ok(Codes { letters, distances })
    }

    fn packed(&mut self, codes: &Codes, out: &mut Vec<u8>, most: usize) -> Result<()> {
        loop {
            let letter = self.letter(&codes.letters)?;
            if letter < 256 {
                self.room(out, 1, most)?;
                out.push(letter as u8);
                continue;
            }
            if letter == 256 {
                return Ok(());
            }
            let length = match u32::from(letter) - 257 {
                short @ 0..8 => short + 3,
                step @ 8..28 => {
                    let bits = step / 4 - 1;
                    ((4 + step % 4) << bits) + 3 + self.take(bits)?
                }
                28 => 258,
                _ => return Err(self.error("a length that doesn't exist")),
            };
            let distance = match u32::from(self.letter(&codes.distances)?) {
                near @ 0..4 => near + 1,
                step @ 4..30 => {
                    let bits = step / 2 - 1;
                    ((2 + step % 2) << bits) + 1 + self.take(bits)?
                }
                _ => return Err(self.error("a distance that doesn't exist")),
            };
            let (length, distance) = (length as usize, distance as usize);
            self.room(out, length, most)?;
            let start = out.len().checked_sub(distance).ok_or_else(|| self.error("a repeat from before the start"))?;
            // What is repeated may still be growing.
            (start..start + length).for_each(|place| out.push(out[place]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(packed: &[u8], length: usize) -> Result<Vec<u8>> {
        unzip("TEST", packed, 0, length)
    }

    #[test]
    fn unpacks_repeats_that_overlap() {
        // What zlib makes of it, with the fixed codes.
        let packed = [0x78, 0xda, 0x4b, 0x4c, 0x4a, 0x4e, 0x84, 0x21, 0x00, 0x1d, 0xe0, 0x04, 0x99];
        assert_eq!(unpack(&packed, 12).as_deref(), Ok(&b"abcabcabcabc"[..]));
        assert!(unpack(&packed, 11).is_err() && unpack(&packed, 13).is_err());
        assert!((0..9).all(|end| unpack(&packed[..end], 12).is_err()));
    }

    #[test]
    fn unpacks_what_isnt_packed() {
        let packed = [&[0x78, 0x01, 0, 2, 0, 0xfd, 0xff, 7, 8, 1, 1, 0, 0xfe, 0xff, 9][..], &[0; 4]].concat();
        assert_eq!(unpack(&packed, 3), Ok(vec![7, 8, 9]));
        assert!(unpack(&packed, 2).is_err(), "no more comes out than fits");
    }
}
