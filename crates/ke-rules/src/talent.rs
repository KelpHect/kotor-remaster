use crate::table::{Table, TableError};

/// What a power or a feat is good for. Scripts choose by this what a creature does in a fight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Talent {
    /// Its group: four digits of four bits, each of which says one thing, such as whether it helps or harms and whom.
    pub category: i32,
    /// How hard an opponent it is meant for. Of several that fit, scripts take the one for the hardest.
    pub max_challenge: i32,
}

impl Talent {
    /// Whether it belongs to the group that a script asks for. A digit F there stands for everything. K1 0x005a5d70.
    pub fn is_in(self, group: i32) -> bool {
        (0..4)
            .map(|digit| 0xF << (4 * digit))
            .all(|digit| group & digit == digit || group & digit == self.category & digit)
    }
}

/// Reads the columns of `feat.2da` or `spells.2da`.
pub(crate) fn read_talents(table: &Table) -> Result<impl Fn(usize) -> Talent, TableError> {
    let (category, max_challenge) = (table.column("category")?, table.column("maxcr")?);
    Ok(move |row| Talent { category: category.int(row), max_challenge: max_challenge.int(row) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_can_leave_digits_open() {
        let heal = Talent { category: 0x1808, max_challenge: 3 };
        assert!([0x1808, 0xF808, 0x1FF8, 0xFFFF].into_iter().all(|group| heal.is_in(group)));
        assert!([0x2808, 0x1F09, 0].into_iter().all(|group| !heal.is_in(group)));
    }
}
