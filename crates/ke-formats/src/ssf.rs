use crate::{Reader, Result};

/// The sound set of a creature: which lines it says when it attacks, is hit, dies and so on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ssf {
    lines: Vec<Option<u32>>,
}

impl Ssf {
    /// Reads a sound set.
    ///
    /// # Errors
    ///
    /// Fails when the file isn't SSF V1.1 or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let start = Reader::new("SSF", bytes);
        let mut header = start.clone();
        if header.array()? != *b"SSF V1.1" {
            return Err(start.error("not SSF V1.1"));
        }
        let mut table = start.at(header.u32()? as usize)?;
        if !table.remaining().is_multiple_of(4) {
            return Err(table.error("the last line is cut off"));
        }
        let mut lines = Vec::with_capacity(table.remaining() / 4);
        while table.remaining() > 0 {
            lines.push(Some(table.u32()?).filter(|strref| *strref != u32::MAX));
        }
        Ok(Self { lines })
    }

    /// The place in the table of all texts of one line. The entry there also names its sound file.
    ///
    /// The games count from 0 to 27 (K1 0x00678820 takes this number plus one): six battle cries, three answers when
    /// selected, three grunts when attacking, two when hit, then low health, death, critical hit, target immune, mine laid,
    /// mine disarmed, stealth, search, unlocking, unlocking failed, unlocked, left the party, rejoined it, poisoned. The
    /// files have more entries, all empty.
    pub fn line(&self, index: usize) -> Option<u32> {
        self.lines.get(index).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    #[test]
    fn lines_and_empty_places() -> Result<()> {
        let mut bytes = b"SSF V1.1\x0c\0\0\0".to_vec();
        bytes.extend([7_u32, u32::MAX, 9].iter().flat_map(|strref| strref.to_le_bytes()));
        let set = Ssf::read(&bytes)?;
        assert_eq!([0, 1, 2, 3].map(|index| set.line(index)), [Some(7), None, Some(9), None]);
        assert!(Ssf::read(&bytes[..bytes.len() - 1]).is_err());
        assert!(Ssf::read(b"SSF V1.0\x0c\0\0\0").is_err());
        Ok(())
    }

    #[test]
    fn survives_damage() {
        let bytes = [&b"SSF V1.1\x0c\0\0\0"[..], &[7; 112]].concat();
        damage(&bytes, |bytes| Ssf::read(bytes).ok().map(|set| 1 + 8 * set.lines.len()));
    }
}
