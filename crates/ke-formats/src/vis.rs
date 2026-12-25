use crate::{CodePage, FormatError, ResRef, Result, scan};

/// Which rooms of an area can be seen from each other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vis {
    /// Two rooms, by their models. Seeing is mutual: the original enters each pair at both rooms (K1 0x00454940, K2
    /// 0x0046feb0), also when the file has it at one of them only.
    pub pairs: Vec<(ResRef, ResRef)>,
}

impl Vis {
    /// Reads the file (K1 0x004568d0, K2 0x0046fbd0): a line with a room and a number, then as many lines with a room each.
    /// What stands between two such groups is skipped.
    ///
    /// # Errors
    ///
    /// Fails when a word can't be the name of a room.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let room = |name: &str| {
            let problem = || format!("`{name}` isn't the name of a room").into();
            ResRef::new(name).ok_or_else(|| FormatError { format: "VIS", offset: 0, problem: problem() })
        };
        let text = CodePage::Western.decode(bytes);
        let mut lines = text.lines().map(str::split_ascii_whitespace);
        let mut pairs = Vec::new();
        while let Some(mut line) = lines.next() {
            let (Some(from), Some(count)) = (line.next(), line.next()) else { continue };
            let from = room(from)?;
            for _ in 0..scan::int(count) {
                let Some(mut line) = lines.next() else { break };
                if let Some(to) = line.next() {
                    pairs.push((from, room(to)?));
                }
            }
        }
        Ok(Self { pairs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    #[test]
    fn groups_of_rooms() -> Result<()> {
        let pair = |a, b| (ResRef::new(a).expect("short"), ResRef::new(b).expect("short"));
        let vis =
            Vis::read(b"m01aa_01a 2\r\n  M01aa_01b\r\n  m01aa_01c\r\n  m01aa_01d\r\n\r\nm01aa_01b 1\r\n  m01aa_01c")?;
        let expected = [("m01aa_01a", "m01aa_01b"), ("m01aa_01a", "m01aa_01c"), ("m01aa_01b", "m01aa_01c")];
        assert_eq!(vis.pairs, expected.map(|(a, b)| pair(a, b)), "the number counts, not the indentation");
        assert_eq!(Vis::read(b"")?.pairs, []);
        assert!(Vis::read(b"room 1\n  a_name_that_is_too_long").is_err());
        Ok(())
    }

    #[test]
    fn survives_damage() {
        let text = b"m01aa_01a 2\r\n  M01aa_01b\r\n  m01aa_01c\r\nm01aa_01b 1\r\n  m01aa_01c\r\n";
        damage(text, |bytes| Vis::read(bytes).ok().map(|vis| 1 + 32 * vis.pairs.len()));
    }
}
