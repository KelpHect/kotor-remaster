use ke_formats::gff::Gender;
use ke_formats::{Ltr, ResId, ResRef, ResType};

use crate::content::Content;
use crate::random::Random;

/// How many letters the two names have together, more or less.
const LENGTH: usize = 15;

/// Makes up a first and a last name. Empty when the tables with the letters are missing (K1 0x006f9bf0, 0x007118c0).
pub(super) fn make_up(content: &Content, gender: Gender, random: &mut Random) -> String {
    let first = if gender == Gender::Female { "humanf" } else { "humanm" };
    let (Some(first), Some(last)) = (letters(content, first), letters(content, "humanl")) else { return String::new() };
    let third = LENGTH / 3;
    let mut shortest = third + random.below(third as i32) as usize;
    while shortest > 0 {
        // The tables don't always give a name of some length. Then first names are tried that are longer, and after them
        // shorter ones.
        for length in shortest..2 * third {
            let names =
                [(first, length), (last, LENGTH - length)].map(|(table, length)| name(content, table, length, random));
            if let [Some(first), Some(last)] = names {
                return format!("{first} {last}");
            }
        }
        shortest -= 1;
    }
    String::new()
}

fn letters<'a>(content: &'a Content, name: &str) -> Option<&'a Ltr> {
    content.get(ResId::new(ResRef::new(name)?, ResType::LTR))
}

/// Makes up one name. While `namefilter.2da` has it, another one takes its place, which can be of any length (K1
/// 0x00711390).
fn name(content: &Content, letters: &Ltr, length: usize, random: &mut Random) -> Option<String> {
    let mut length = Some(length);
    // The original has no end to this.
    for _ in 0..1000 {
        let name = letters.name(length.take(), &mut || random.draw() as u32)?;
        if !is_forbidden(content, &name) {
            return Some(name);
        }
    }
    None
}

fn is_forbidden(content: &Content, name: &str) -> bool {
    content.table("namefilter").is_some_and(|table| {
        let column = table.column("name");
        (0..table.rows()).any(|row| table.text(row, column).is_some_and(|other| other.eq_ignore_ascii_case(name)))
    })
}
