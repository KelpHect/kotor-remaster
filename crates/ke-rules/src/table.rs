use std::error::Error;
use std::fmt;

use crate::FeatId;
use ke_formats::TwoDa;

/// Why the rules couldn't be read from the game's tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableError {
    /// The table, such as `classes`.
    pub table: String,
    /// What is wrong with it.
    pub problem: String,
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.2da: {}", self.table, self.problem)
    }
}

impl Error for TableError {}

/// Where the tables come from: gives the table with a name, or nothing when there is none.
pub(crate) struct Source<F>(F);

impl<F: FnMut(&str) -> Option<TwoDa>> Source<F> {
    pub fn new(find: F) -> Self {
        Self(find)
    }

    pub fn table(&mut self, name: &str) -> Result<Table, TableError> {
        let name = name.to_ascii_lowercase();
        match (self.0)(&name) {
            Some(data) => Ok(Table { name, data }),
            None => Err(TableError { table: name, problem: "there is no such table".into() }),
        }
    }
}

/// A table that knows its name, so that an error can say where it is.
#[derive(Debug)]
pub(crate) struct Table {
    name: String,
    data: TwoDa,
}

impl Table {
    pub fn rows(&self) -> usize {
        self.data.rows()
    }

    /// The column with this name, without regard to case.
    pub fn column(&self, name: &str) -> Result<Column<'_>, TableError> {
        match self.data.columns().iter().find(|column| column.eq_ignore_ascii_case(name)) {
            Some(name) => Ok(Column { table: self, name, index: self.data.column(name) }),
            None => Err(self.error(format!("the column {name} is missing"))),
        }
    }

    /// The column at `index`, from 0.
    pub fn column_at(&self, index: usize) -> Option<Column<'_>> {
        let name = self.data.columns().get(index)?;
        Some(Column { table: self, name, index: self.data.column(name) })
    }

    pub fn error(&self, problem: String) -> TableError {
        TableError { table: self.name.clone(), problem }
    }
}

/// One column of a table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column<'a> {
    table: &'a Table,
    name: &'a str,
    index: ke_formats::Column,
}

impl<'a> Column<'a> {
    /// The text in a cell, or `None` when it is empty.
    pub fn text(self, row: usize) -> Option<&'a str> {
        self.table.data.text(row, self.index)
    }

    /// The number in a cell, or `None` when it is empty.
    pub fn find(self, row: usize) -> Option<i32> {
        self.table.data.int(row, self.index)
    }

    /// The number in a cell. An empty cell counts as 0, as it does for the original (K1 0x00413660).
    pub fn int(self, row: usize) -> i32 {
        self.find(row).unwrap_or(0)
    }

    /// The number with a fraction in a cell, or `None` when it is empty.
    pub fn find_float(self, row: usize) -> Option<f32> {
        self.table.data.float(row, self.index)
    }

    /// The number with a fraction in a cell, 0 when it is empty.
    pub fn float(self, row: usize) -> f32 {
        self.find_float(row).unwrap_or(0.0)
    }

    /// Whether the number in a cell isn't 0.
    pub fn flag(self, row: usize) -> bool {
        self.int(row) != 0
    }

    /// The number in a cell, as long as it fits.
    pub fn number<T: TryFrom<i32>>(self, row: usize) -> Result<T, TableError> {
        let number = self.int(row);
        T::try_from(number).map_err(|_| self.error(row, format!("{number} is out of range")))
    }

    /// The number of a row in some table, or `None` when the cell is empty or holds a negative number.
    pub fn row_number(self, row: usize) -> Result<Option<u16>, TableError> {
        match self.find(row).filter(|number| *number >= 0) {
            Some(_) => self.number(row).map(Some),
            None => Ok(None),
        }
    }

    pub fn error(self, row: usize, problem: impl fmt::Display) -> TableError {
        self.table.error(format!("row {row}, column {}: {problem}", self.name))
    }
}

/// The feats that several columns name, without the empty cells.
pub(crate) fn feats_in(columns: &[Column], row: usize) -> Result<Vec<FeatId>, TableError> {
    columns.iter().filter_map(|column| column.row_number(row).transpose()).map(|feat| feat.map(FeatId)).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A table from rows of words; `****` is an empty cell. The first line has the columns.
    pub fn table(text: &str) -> TwoDa {
        let text = text.trim_start_matches('\n');
        TwoDa::read(format!("2DA V2.0\n\n{text}").as_bytes()).expect("a table written by the test")
    }

    fn named(text: &str) -> Table {
        Source::new(|_: &str| Some(table(text))).table("TEST").expect("the table is there")
    }

    #[test]
    fn an_empty_cell_is_zero_but_can_be_told_apart() {
        let table = named("a b\n0 7 ****\n1 **** 0x10");
        let (a, b) = (table.column("A").expect("a"), table.column("b").expect("b"));
        assert_eq!((a.int(0), b.int(0), b.find(0)), (7, 0, None));
        assert_eq!((a.find(1), b.int(1)), (None, 16));
    }

    #[test]
    fn errors_say_where_the_mistake_is() {
        let table = named("hitdie\n0 10\n1 300");
        let column = table.column("HitDie").expect("the column is there");
        assert_eq!(column.number::<u8>(0), Ok(10));
        let error = column.number::<u8>(1).expect_err("300 doesn't fit");
        assert_eq!(error.to_string(), "test.2da: row 1, column hitdie: 300 is out of range");
        let error = table.column("forcedie").expect_err("no such column");
        assert_eq!(error.to_string(), "test.2da: the column forcedie is missing");
        let error = Source::new(|_: &str| None).table("feat").expect_err("no such table");
        assert_eq!(error.to_string(), "feat.2da: there is no such table");
    }

    #[test]
    fn a_negative_row_number_is_none() {
        let table = named("next\n0 -1\n1 ****\n2 5\n3 70000");
        let next = table.column("next").expect("the column is there");
        assert_eq!([next.row_number(0), next.row_number(1), next.row_number(2)], [Ok(None), Ok(None), Ok(Some(5))]);
        assert!(next.row_number(3).is_err());
    }
}
