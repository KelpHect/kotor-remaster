use crate::{Reader, Result};

/// The mouth shapes that go with a voice file.
#[derive(Clone, Debug, PartialEq)]
pub struct Lip {
    /// How long the line is, in seconds.
    pub length: f32,
    /// When the mouth takes which shape, in the order of time.
    pub keys: Vec<LipKey>,
}

/// A mouth shape at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LipKey {
    /// Seconds from the start of the line.
    pub time: f32,
    /// One of the 16 shapes: a frame of the head's animation `talk`.
    pub shape: u8,
}

impl Lip {
    /// Reads the mouth shapes of a line.
    ///
    /// # Errors
    ///
    /// Fails when the file isn't LIP V1.0 or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new("LIP", bytes);
        let start = reader.clone();
        if reader.array()? != *b"LIP V1.0" {
            return Err(start.error("not LIP V1.0"));
        }
        let length = reader.f32()?;
        let count = reader.count(5)?;
        let mut keys = Vec::with_capacity(count);
        for _ in 0..count {
            let key = LipKey { time: reader.f32()?, shape: reader.u8()? };
            if key.shape > 15 || !key.time.is_finite() {
                return Err(reader.error("no such mouth shape or time"));
            }
            keys.push(key);
        }
        Ok(Self { length, keys })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    #[test]
    fn keys_in_their_order() -> Result<()> {
        let mut bytes = b"LIP V1.0".to_vec();
        bytes.extend(1.5_f32.to_le_bytes());
        bytes.extend(2_u32.to_le_bytes());
        for (time, shape) in [(0.0_f32, 3), (1.5, 15)] {
            bytes.extend(time.to_le_bytes());
            bytes.push(shape);
        }
        let lip = Lip::read(&bytes)?;
        assert_eq!(lip.length, 1.5);
        assert_eq!(lip.keys, [LipKey { time: 0.0, shape: 3 }, LipKey { time: 1.5, shape: 15 }]);
        assert!(Lip::read(&bytes[..bytes.len() - 1]).is_err());
        let last = bytes.len() - 1;
        bytes[last] = 16;
        assert!(Lip::read(&bytes).is_err(), "there are 16 shapes");
        Ok(())
    }

    #[test]
    fn survives_damage() {
        let bytes = [&b"LIP V1.0\0\0\x80\x3f\x06\0\0\0"[..], &[0, 0, 0, 0x3f, 4].repeat(6)].concat();
        damage(&bytes, |bytes| Lip::read(bytes).ok().map(|lip| 1 + 8 * lip.keys.len()));
    }
}
