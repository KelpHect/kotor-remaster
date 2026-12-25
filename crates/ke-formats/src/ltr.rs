use crate::{Reader, Result};

const LETTERS: &[u8; 28] = b"abcdefghijklmnopqrstuvwxyz'-";

/// How often letters follow each other, from which the games make up names.
///
/// A row has one number per letter: the chance that it is this letter or one before it. A letter that can't come has 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Ltr {
    first: Vec<f32>,
    /// The second letter, by the first.
    second: Vec<f32>,
    /// The third letter, by the first two.
    third: Vec<f32>,
    /// Any later letter but the last, by the two before it.
    middle: Vec<f32>,
    /// The last letter, by the two before it.
    last: Vec<f32>,
}

impl Ltr {
    /// Reads the table.
    ///
    /// # Errors
    ///
    /// Fails when the file isn't LTR V1.0 for 28 letters, or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new("LTR", bytes);
        let start = reader.clone();
        if reader.array()? != *b"LTR V1.0" || reader.u8()? != 28 {
            return Err(start.error("not LTR V1.0 for 28 letters"));
        }
        // There are nine tables: for the start, the middle and the end of a name, by no letter, one letter or two letters
        // before. The original looks into five of them (K1 0x00711390).
        let mut tables = |rows: usize| -> Result<[Vec<f32>; 3]> {
            let mut tables = [const { Vec::new() }; 3];
            for _ in 0..rows {
                for table in &mut tables {
                    let (row, _) = reader.bytes(4 * LETTERS.len())?.as_chunks();
                    table.extend(row.iter().map(|number| f32::from_le_bytes(*number)));
                }
            }
            Ok(tables)
        };
        let [first, ..] = tables(1)?;
        let [second, ..] = tables(LETTERS.len())?;
        let [third, middle, last] = tables(LETTERS.len() * LETTERS.len())?;
        Ok(Self { first, second, third, middle, last })
    }

    /// Makes up a name of about `length` letters, or of any length (K1 0x00711390). `None` when that came to nothing five
    /// times.
    ///
    /// `random` returns numbers from 0 to 32767, as `rand` of the original's C library does. The original tries again
    /// when the name is in `namefilter.2da`; that is up to the caller.
    pub fn name(&self, length: Option<usize>, random: &mut dyn FnMut() -> u32) -> Option<String> {
        let mut failures = 0;
        while failures < 5 {
            let mut name = self.start(random)?;
            loop {
                let row = name[name.len() - 2] * LETTERS.len() + name[name.len() - 1];
                let chance = chance(random);
                if random() % 12 <= name.len() as u32 || length == Some(name.len() + 1) {
                    let Some(letter) = pick(&self.last, row, chance) else { break };
                    name.push(letter);
                    let mut name: String = name.into_iter().map(|letter| char::from(LETTERS[letter])).collect();
                    name[..1].make_ascii_uppercase();
                    return Some(name);
                }
                match pick(&self.middle, row, chance) {
                    Some(letter) => name.push(letter),
                    None if name.len() > 3 => drop(name.pop()),
                    None => break,
                }
            }
            failures += 1;
        }
        None
    }

    /// The first three letters. The original looks for them until it finds some, which it never would in a table of zeros.
    fn start(&self, random: &mut dyn FnMut() -> u32) -> Option<Vec<usize>> {
        for _ in 0..10_000 {
            let Some(first) = pick(&self.first, 0, chance(random)) else { continue };
            let Some(second) = pick(&self.second, first, chance(random)) else { continue };
            let Some(third) = pick(&self.third, first * LETTERS.len() + second, chance(random)) else { continue };
            return Some(vec![first, second, third]);
        }
        None
    }
}

/// From 0 to 1.
fn chance(random: &mut dyn FnMut() -> u32) -> f32 {
    (f64::from(random()) * f64::from(0.000_030_518_51_f32)) as f32
}

fn pick(table: &[f32], row: usize, chance: f32) -> Option<usize> {
    table[row * LETTERS.len()..][..LETTERS.len()].iter().position(|letter| chance < *letter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    /// A file in which every row of a table has the same numbers: `start`, `middle` and `end`.
    fn file(start: [f32; 28], middle: [f32; 28], end: [f32; 28]) -> Vec<u8> {
        let mut bytes = b"LTR V1.0\x1c".to_vec();
        for _ in 0..1 + 28 + 28 * 28 {
            bytes.extend([start, middle, end].iter().flatten().flat_map(|number| number.to_le_bytes()));
        }
        bytes
    }

    fn only(letters: &[(usize, f32)]) -> [f32; 28] {
        std::array::from_fn(|letter| {
            letters.iter().find(|(known, _)| *known == letter).map_or(0.0, |(_, chance)| *chance)
        })
    }

    #[test]
    fn makes_up_a_name() -> Result<()> {
        // Names start with a or b, go on with c, and end with an apostrophe.
        let table = Ltr::read(&file(only(&[(0, 0.5), (1, 1.1)]), only(&[(2, 1.1)]), only(&[(26, 1.1)])))?;
        // Three letters; then for every other letter its chance and whether the name ends: 11 is no, 0 is yes.
        let mut numbers = [0, 20000, 0, 5, 11, 5, 11, 5, 0].into_iter();
        let mut random = || numbers.next().expect("no more numbers are asked for");
        assert_eq!(table.name(None, &mut random).as_deref(), Some("Abacc'"));

        let mut numbers = [0, 0, 0, 5, 11, 5, 11].into_iter();
        let mut random = || numbers.next().expect("no more numbers are asked for");
        assert_eq!(table.name(Some(5), &mut random).as_deref(), Some("Aaac'"), "the length ends it");
        Ok(())
    }

    #[test]
    fn gives_up() -> Result<()> {
        let table = Ltr::read(&file(only(&[(0, 1.1)]), only(&[]), only(&[])))?;
        let mut asked = 0;
        assert_eq!(
            table.name(None, &mut || {
                asked += 1;
                0
            }),
            None
        );
        assert_eq!(asked, 5 * 5, "five times three letters, a chance and the question whether to end");
        assert_eq!(Ltr::read(&file(only(&[]), only(&[]), only(&[])))?.name(None, &mut || 0), None, "no first letter");
        Ok(())
    }

    #[test]
    fn refuses_other_files() {
        let bytes = file([1.0; 28], [1.0; 28], [1.0; 28]);
        assert!(Ltr::read(&bytes).is_ok());
        assert!(Ltr::read(&bytes[..bytes.len() - 1]).is_err());
        assert!(Ltr::read(b"LTR V1.0\x1a").is_err(), "26 letters");
    }

    #[test]
    fn survives_damage() {
        let bytes = file([0.5; 28], [0.5; 28], [0.5; 28]);
        damage(&bytes[..bytes.len()], |bytes| {
            let table = Ltr::read(bytes).ok()?;
            let mut number = 0_u32;
            let mut random = || {
                number = number.wrapping_mul(214_013).wrapping_add(2_531_011);
                (number >> 16) & 0x7fff
            };
            Some(1 + table.name(None, &mut random).map_or(0, |name| name.len()))
        });
    }
}
