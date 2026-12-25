use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::Hash;

use crate::{CodePage, FormatError, Reader, Result, scan};

const FORMAT: &str = "2DA";

/// A table: named columns, labelled rows, and cells that hold a text, a number or nothing.
///
/// Rows are asked for by their index, as the games do; [`TwoDa::row`] finds one by its label. Numbers are read from the
/// text once, when the table is read.
#[derive(Clone, Debug)]
pub struct TwoDa {
    columns: Vec<String>,
    labels: Vec<String>,
    /// The rows in the order of their labels.
    by_label: Vec<u32>,
    /// For every cell, row by row, the place of its value in `values`.
    cells: Vec<u32>,
    /// Every different value once, in the order of first use.
    values: Vec<Value>,
    /// The value of every cell outside the table.
    default: Value,
    /// What ends a name in the binary form.
    separator: u8,
}

/// A column of one table, found once by its name and then used for many rows. A column that the table doesn't have is
/// empty in every row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column(Option<usize>);

#[derive(Clone, Debug, Default)]
struct Value {
    text: String,
    int: i32,
    float: f32,
}

impl TwoDa {
    /// Reads the binary form (V2.b), which the games ship, or the text form (V2.0), which mods may use.
    ///
    /// # Errors
    ///
    /// Fails when the file is neither or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(FORMAT, bytes);
        match &reader.array()? {
            b"2DA V2.b" => Self::read_binary(reader),
            b"2DA V2.0" => Self::read_text(&reader),
            _ => Err(FormatError { format: FORMAT, offset: 0, problem: "neither 2DA V2.b nor 2DA V2.0".into() }),
        }
    }

    fn read_binary(mut reader: Reader) -> Result<Self> {
        while matches!(rest(&reader)?.first(), Some(b'\n' | b'\r')) {
            reader.u8()?;
        }
        let mut columns = Vec::new();
        let mut separator = b'\t';
        loop {
            let (column, end) = name(&mut reader)?;
            if column.is_empty() {
                break;
            }
            columns.push(decode(column));
            separator = end;
        }
        let rows = reader.count(1 + 2 * columns.len())?;
        let labels = (0..rows).map(|_| Ok(decode(name(&mut reader)?.0))).collect::<Result<_>>()?;
        let (offsets, _) = reader.bytes(2 * rows * columns.len())?.as_chunks();
        // The length of the texts, which the original doesn't look at either.
        reader.u16()?;
        let texts = reader;
        let mut cells = Cells::default();
        let mut read = 0;
        for offset in offsets {
            let offset = usize::from(u16::from_le_bytes(*offset));
            cells.add(offset, || {
                let text = texts.at(texts.offset() + offset)?;
                let bytes = rest(&text)?;
                let length = bytes.iter().position(|byte| *byte == 0);
                let length = length.ok_or_else(|| text.error("the text of a cell doesn't end"))?;
                // Without this a small damaged file could ask for the same text from every byte of it on.
                read += length + 1;
                if read > texts.remaining() {
                    return Err(text.error("the texts of the cells overlap"));
                }
                Ok(Value::new(&bytes[..length], scan::any_int))
            })?;
        }
        Ok(Self::new(columns, labels, cells, Value::default(), separator))
    }

    /// K1 0x004143b0, K2 0x0071c3d0.
    fn read_text(reader: &Reader) -> Result<Self> {
        let mut lines = Lines { rest: rest(reader)? }.peekable();
        let default = lines.peek().and_then(|line| default_value(line.clone()));
        if default.is_some() {
            lines.next();
        }
        let default = default.unwrap_or_default();
        let columns = lines.next().ok_or_else(|| reader.error("the table has no columns"))?;
        let columns: Vec<String> = columns.map(decode).collect();
        let mut labels = Vec::new();
        let mut cells = Cells::default();
        for mut line in lines {
            labels.push(decode(line.next().unwrap_or_default()));
            for _ in 0..columns.len() {
                let text = match line.next() {
                    Some(b"****") => b"",
                    Some(text) => text,
                    None => default,
                };
                cells.add(text, || Ok(Value::new(text, text_int)))?;
            }
        }
        Ok(Self::new(columns, labels, cells, Value::new(default, text_int), b'\t'))
    }

    fn new<K>(columns: Vec<String>, labels: Vec<String>, cells: Cells<K>, default: Value, separator: u8) -> Self {
        let mut by_label: Vec<u32> = (0..labels.len() as u32).collect();
        by_label.sort_by(|a, b| caseless(&labels[*a as usize], &labels[*b as usize]));
        Self { columns, labels, by_label, cells: cells.cells, values: cells.values, default, separator }
    }

    /// This table with the changes of another one, as mods make them (docs/MODDING_API.md).
    ///
    /// Rows are matched by their labels and columns by their names. A cell that isn't empty in `changes` replaces the one
    /// here. Rows and columns that this table doesn't have are added at the end.
    pub fn with_changes(&self, changes: &Self) -> Self {
        let mut columns = self.columns.clone();
        columns.extend(changes.columns.iter().filter(|name| self.column(name).0.is_none()).cloned());
        let mut labels = self.labels.clone();
        labels.extend(changes.labels.iter().filter(|label| self.row(label).is_none()).cloned());
        let places: Vec<_> = columns.iter().map(|name| (self.column(name), changes.column(name))).collect();
        let mut cells = Cells::default();
        for (row, label) in labels.iter().enumerate() {
            // Of several rows with one label the first is changed.
            let changed = changes.row(label).filter(|_| self.row(label).is_none_or(|first| first == row));
            for (old, new) in &places {
                let new = changed.map_or("", |changed| changes.text_in_file(changed, *new));
                let text = if new.is_empty() { self.text_in_file(row, *old) } else { new };
                // Reading and adding can't fail for a text that is there.
                let _ = cells.add(text, || Ok(Value::new(&encode(text), scan::any_int)));
            }
        }
        Self::new(columns, labels, cells, self.default.clone(), self.separator)
    }

    /// Writes the binary form. For a table of the games these are the bytes it was read from.
    ///
    /// # Errors
    ///
    /// Fails when the cells hold more text than the 65535 bytes that the format can address.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut texts = Vec::new();
        let mut offsets = Vec::with_capacity(self.values.len());
        for value in &self.values {
            offsets.push(texts.len() as u16);
            texts.extend(encode(&value.text));
            texts.push(0);
        }
        let length = u16::try_from(texts.len()).map_err(|_| FormatError {
            format: FORMAT,
            offset: 0,
            problem: format!("the cells hold {} bytes of text, 65535 are possible", texts.len()).into(),
        })?;

        let mut bytes = b"2DA V2.b\n".to_vec();
        for column in &self.columns {
            bytes.extend(encode(column));
            bytes.push(self.separator);
        }
        bytes.push(0);
        bytes.extend((self.labels.len() as u32).to_le_bytes());
        for label in &self.labels {
            bytes.extend(encode(label));
            bytes.push(self.separator);
        }
        bytes.extend(self.cells.iter().flat_map(|cell| offsets[*cell as usize].to_le_bytes()));
        bytes.extend(length.to_le_bytes());
        bytes.extend(texts);
        Ok(bytes)
    }

    /// How many rows the table has.
    pub fn rows(&self) -> usize {
        self.labels.len()
    }

    /// The names of the columns, written as in the file.
    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    /// The label of a row, written as in the file.
    pub fn label(&self, row: usize) -> Option<&str> {
        self.labels.get(row).map(String::as_str)
    }

    /// The first row with this label, without regard to case.
    pub fn row(&self, label: &str) -> Option<usize> {
        let place = self.by_label.partition_point(|row| caseless(&self.labels[*row as usize], label).is_lt());
        let row = *self.by_label.get(place)? as usize;
        self.labels[row].eq_ignore_ascii_case(label).then_some(row)
    }

    /// The column with this name, without regard to case.
    pub fn column(&self, name: &str) -> Column {
        Column(self.columns.iter().position(|column| column.eq_ignore_ascii_case(name)))
    }

    /// The text of a cell, or `None` when it is empty.
    pub fn text(&self, row: usize, column: Column) -> Option<&str> {
        self.value(row, column).map(|value| value.text.as_str())
    }

    /// The whole number in a cell, or `None` when it is empty. A text that isn't a number counts as 0.
    pub fn int(&self, row: usize, column: Column) -> Option<i32> {
        self.value(row, column).map(|value| value.int)
    }

    /// The number in a cell, or `None` when it is empty. A text that isn't a number counts as 0.
    pub fn float(&self, row: usize, column: Column) -> Option<f32> {
        self.value(row, column).map(|value| value.float)
    }

    /// The text of a cell, empty outside the table.
    fn text_in_file(&self, row: usize, column: Column) -> &str {
        let cell = column.0.and_then(|column| self.cells.get(row * self.columns.len() + column));
        cell.map_or("", |value| &self.values[*value as usize].text)
    }

    /// A cell outside the table has the value of the DEFAULT line, which only the text form can have. The original hands
    /// that value out too, but adds that the cell is empty (K1 0x00413660, K2 0x0071b8b0).
    fn value(&self, row: usize, column: Column) -> Option<&Value> {
        let cell = column.0.filter(|_| row < self.labels.len()).map(|column| row * self.columns.len() + column);
        let value = cell.map_or(&self.default, |cell| &self.values[self.cells[cell] as usize]);
        (!value.text.is_empty()).then_some(value)
    }
}

impl Value {
    /// `int` is how this form of the file writes whole numbers.
    fn new(text: &[u8], int: fn(&str) -> i32) -> Self {
        let text = decode(text);
        Self { int: int(&text), float: scan::float(&text), text }
    }
}

/// The cells of a table while it is read. `K` tells their texts apart.
struct Cells<K> {
    cells: Vec<u32>,
    values: Vec<Value>,
    places: HashMap<K, u32>,
}

impl<K> Default for Cells<K> {
    fn default() -> Self {
        Self { cells: Vec::new(), values: Vec::new(), places: HashMap::new() }
    }
}

impl<K: Eq + Hash> Cells<K> {
    fn add(&mut self, text: K, value: impl FnOnce() -> Result<Value>) -> Result<()> {
        let place = match self.places.entry(text) {
            Entry::Occupied(place) => *place.get(),
            Entry::Vacant(place) => {
                self.values.push(value()?);
                *place.insert(self.values.len() as u32 - 1)
            }
        };
        self.cells.push(place);
        Ok(())
    }
}

fn rest<'a>(reader: &Reader<'a>) -> Result<&'a [u8]> {
    reader.clone().bytes(reader.remaining())
}

/// The name up to the next tab or zero, and which of the two it was. The tables in K1's `global.rim` and
/// `miniglobal.rim` have zeros where all others have tabs.
fn name<'a>(reader: &mut Reader<'a>) -> Result<(&'a [u8], u8)> {
    let length = rest(reader)?.iter().position(|byte| matches!(byte, b'\t' | 0));
    let length = length.ok_or_else(|| reader.error("a name doesn't end"))?;
    Ok((reader.bytes(length)?, reader.u8()?))
}

/// The games' tables are plain ASCII. Mods have other letters in names nobody reads, and this keeps their bytes.
fn decode(bytes: &[u8]) -> String {
    CodePage::Western.decode(bytes)
}

fn encode(text: &str) -> Vec<u8> {
    CodePage::Western.encode(text).expect("every text of a table was read from this page")
}

fn caseless(a: &str, b: &str) -> Ordering {
    a.bytes().map(|byte| byte.to_ascii_lowercase()).cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
}

/// The lines of the text form that aren't blank.
struct Lines<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Lines<'a> {
    type Item = Words<'a>;

    fn next(&mut self) -> Option<Words<'a>> {
        let start = self.rest.iter().position(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))?;
        let line = &self.rest[start..];
        let length = line.iter().position(|byte| matches!(byte, b'\r' | b'\n')).unwrap_or(line.len());
        self.rest = &line[length..];
        Some(Words { rest: line })
    }
}

/// The words of a line. Quotes hold a word with blanks together, even past the end of the line (K1 0x004137e0, K2
/// 0x0071c180).
#[derive(Clone)]
struct Words<'a> {
    /// From the next word to the end of the file.
    rest: &'a [u8],
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let start = self.rest.iter().position(|byte| !matches!(byte, b' ' | b'\t'))?;
        let rest = &self.rest[start..];
        let end = |rest: &[u8], ends: &[u8]| rest.iter().position(|byte| ends.contains(byte)).unwrap_or(rest.len());
        if let Some(quoted) = rest.strip_prefix(b"\"") {
            let (word, rest) = quoted.split_at(end(quoted, b"\"\0"));
            self.rest = rest.get(1..).unwrap_or_default();
            return Some(word);
        }
        let (word, rest) = rest.split_at(end(rest, b" \t\r\n\0"));
        self.rest = rest;
        (!word.is_empty()).then_some(word)
    }
}

/// The value in a line such as `DEFAULT: 0`, where the colon may be missing or stand alone.
fn default_value<'a>(mut line: Words<'a>) -> Option<&'a [u8]> {
    let word = line.next()?;
    if word.eq_ignore_ascii_case(b"DEFAULT:") {
        return Some(line.next().unwrap_or_default());
    }
    if !word.eq_ignore_ascii_case(b"DEFAULT") {
        return None;
    }
    let value = line.next().unwrap_or_default();
    match value.strip_prefix(b":") {
        Some(b"") => Some(line.next().unwrap_or_default()),
        Some(value) => Some(value),
        None => Some(value),
    }
}

/// A whole number in the text form (K1 0x00413660, K2 0x0071b8b0): hexadecimal after `0x`, else decimal, also after a `0`.
fn text_int(text: &str) -> i32 {
    if text.starts_with("0x") || text.starts_with("0X") { scan::any_int(text) } else { scan::int(text) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    /// A file in the binary form with these names, row labels and cells.
    fn binary(separator: u8, columns: &[&str], rows: &[(&str, &[&str])]) -> Vec<u8> {
        let names = |bytes: &mut Vec<u8>, names: &mut dyn Iterator<Item = &str>| {
            names.for_each(|name| {
                bytes.extend(name.as_bytes());
                bytes.push(separator);
            });
        };
        let mut bytes = b"2DA V2.b\n".to_vec();
        names(&mut bytes, &mut columns.iter().copied());
        bytes.push(0);
        bytes.extend((rows.len() as u32).to_le_bytes());
        names(&mut bytes, &mut rows.iter().map(|(label, _)| *label));
        let mut texts: Vec<u8> = Vec::new();
        let mut known: Vec<(&str, u16)> = Vec::new();
        for cell in rows.iter().flat_map(|(_, cells)| cells.iter()) {
            let place = known.iter().find(|(text, _)| text == cell).map(|(_, place)| *place).unwrap_or_else(|| {
                known.push((cell, texts.len() as u16));
                texts.extend(cell.as_bytes());
                texts.push(0);
                known[known.len() - 1].1
            });
            bytes.extend(place.to_le_bytes());
        }
        bytes.extend((texts.len() as u16).to_le_bytes());
        bytes.extend(texts);
        bytes
    }

    #[test]
    fn changes_replace_cells_and_add_rows_and_columns() {
        let table = TwoDa::read(&sample(b'\t')).expect("valid");
        let changes = b"2DA V2.0\nDEFAULT: 7\n speed Colour label\nBOSS 3 green ****\nnew \"\" red \"Big one\"\n";
        let changed = table.with_changes(&TwoDa::read(changes).expect("valid"));
        assert_eq!(changed.columns(), ["Label", "HitDie", "Speed", "Colour"]);
        let row = |row| {
            changed.columns().iter().map(|name| changed.text_in_file(row, changed.column(name))).collect::<Vec<_>>()
        };
        assert_eq!(row(0), ["Soldier", "10", "5.4", ""], "no change, and the default of the changes doesn't count");
        assert_eq!(row(1), ["Hutt", "", "3", "green"]);
        assert_eq!(row(2), ["Rancor", "10", "****", ""], "the second row with a label stays");
        assert_eq!((changed.label(3), row(3)), (Some("new"), vec!["Big one", "", "", "red"]));
        assert_eq!(changed.int(1, changed.column("speed")), Some(3));
        let read = TwoDa::read(&changed.write().expect("small")).expect("valid");
        assert_eq!(read.write(), changed.write());
    }

    fn sample(separator: u8) -> Vec<u8> {
        binary(
            separator,
            &["Label", "HitDie", "Speed"],
            &[("0", &["Soldier", "10", "5.4"]), ("Boss", &["Hutt", "", "-.5e1x"]), ("boss", &["Rancor", "10", "****"])],
        )
    }

    #[test]
    fn finds_rows_and_columns_whatever_their_case() -> Result<()> {
        let table = TwoDa::read(&sample(b'\t'))?;
        let (label, speed) = (table.column("LABEL"), table.column("speed"));
        assert_eq!((table.rows(), table.columns().len()), (3, 3));
        assert_eq!(table.row("BOSS"), Some(1), "the first of two rows with the same label");
        assert_eq!(table.row("bos"), None);
        assert_eq!(table.label(1), Some("Boss"));
        assert_eq!(table.text(1, label), Some("Hutt"));
        assert_eq!(table.float(0, speed), Some(5.4));
        assert_eq!(table.float(1, speed), Some(-5.0));
        Ok(())
    }

    #[test]
    fn empty_and_missing_cells_have_no_value() -> Result<()> {
        let table = TwoDa::read(&sample(b'\t'))?;
        let hit_die = table.column("hitdie");
        assert_eq!(table.int(0, hit_die), Some(10));
        assert_eq!(table.int(1, hit_die), None);
        assert_eq!(table.int(3, hit_die), None, "past the last row");
        assert_eq!(table.int(0, table.column("cost")), None, "no such column");
        assert_eq!(table.text(2, table.column("speed")), Some("****"), "an ordinary text in this form");
        Ok(())
    }

    /// What `sscanf` of the original's C library makes of these texts.
    #[test]
    fn numbers_in_the_binary_form() -> Result<()> {
        let texts = ["12 34", "-7", "+7", "010", "08", "0x1F", "-0X10", "0x", " \n5", "4294967295", "x1", "3.9"];
        let numbers = [12, -7, 7, 8, 0, 31, -16, 0, 5, -1, 0, 3];
        let table =
            TwoDa::read(&binary(b'\t', &["a"], &texts.each_ref().map(|text| ("", std::slice::from_ref(text)))))?;
        assert_eq!(std::array::from_fn(|row| table.int(row, table.column("a")).unwrap_or(99)), numbers);

        let texts = ["1.5", "+.5", "5.", "1e2", "1e", "1e+", "0x10", "-", "inf", "nan", "."];
        let numbers = [1.5, 0.5, 5.0, 100.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let table =
            TwoDa::read(&binary(b'\t', &["a"], &texts.each_ref().map(|text| ("", std::slice::from_ref(text)))))?;
        assert_eq!(std::array::from_fn(|row| table.float(row, table.column("a")).unwrap_or(99.0)), numbers);
        Ok(())
    }

    #[test]
    fn text_form() -> Result<()> {
        let text =
            b"2DA V2.0\r\n\r\n  Name  \tCost\tSize\r\n0 \"Long Sword\" 010 ****\r\n\t\r\n1 \"\" 0x10 -0x10\n2 Axe";
        let table = TwoDa::read(text)?;
        let [name, cost, size] = ["name", "cost", "size"].map(|column| table.column(column));
        assert_eq!(table.rows(), 3);
        assert_eq!([0, 1, 2].map(|row| table.text(row, name)), [Some("Long Sword"), None, Some("Axe")]);
        assert_eq!(
            [0, 1, 2].map(|row| table.int(row, cost)),
            [Some(10), Some(16), None],
            "a leading 0 isn't octal here"
        );
        assert_eq!([0, 1, 2].map(|row| table.int(row, size)), [None, Some(0), None]);

        let again = TwoDa::read(&table.write()?)?;
        assert_eq!((again.columns(), again.text(0, name)), (table.columns(), Some("Long Sword")));
        Ok(())
    }

    #[test]
    fn default_line_of_the_text_form() -> Result<()> {
        for line in ["DEFAULT: 7", "default 7", "Default : 7", "DEFAULT :7"] {
            let table = TwoDa::read(format!("2DA V2.0\n{line}\na b\n0 1\n1 **** 2\n").as_bytes())?;
            let (a, b) = (table.column("a"), table.column("b"));
            assert_eq!(table.columns(), ["a", "b"], "{line}");
            assert_eq!([table.int(0, a), table.int(0, b)], [Some(1), Some(7)], "{line}: a row that is too short");
            assert_eq!([table.int(1, a), table.int(1, b)], [None, Some(2)], "{line}: an empty cell stays empty");
            assert_eq!([table.int(2, a), table.int(0, table.column("c"))], [Some(7); 2], "{line}: outside the table");
        }
        Ok(())
    }

    #[test]
    fn writes_what_it_read() -> Result<()> {
        for separator in [b'\t', 0] {
            let mut bytes = sample(separator);
            let name = bytes.len() - b"Rancor\0****\0".len();
            bytes[name] = 0xe9;
            assert_eq!(TwoDa::read(&bytes)?.write()?, bytes);
        }
        let empty = binary(b'\t', &["a", "b"], &[]);
        assert_eq!(TwoDa::read(&empty)?.write()?, empty);
        Ok(())
    }

    #[test]
    fn refuses_more_text_than_the_format_can_address() -> Result<()> {
        let rows: String = (0..6000).map(|row| format!("{row} text{row:07}\n")).collect();
        let table = TwoDa::read(format!("2DA V2.0\n\na\n{rows}").as_bytes())?;
        assert_eq!(table.text(5999, table.column("a")), Some("text0005999"));
        let error = table.write().expect_err("72000 bytes of text");
        assert_eq!(error.to_string(), "2DA, byte 0: the cells hold 72000 bytes of text, 65535 are possible");
        Ok(())
    }

    #[test]
    fn refuses_other_files() {
        assert!(TwoDa::read(b"GFF V3.2 and more").is_err());
        assert!(TwoDa::read(b"2DA V2.0\n\n").is_err(), "no columns");
        let bytes = sample(b'\t');
        for length in 0..bytes.len() {
            assert!(TwoDa::read(&bytes[..length]).is_err(), "cut off after {length} bytes");
        }
    }

    #[test]
    fn survives_damage() {
        let read = |bytes: &[u8]| {
            let table = TwoDa::read(bytes).ok()?;
            assert!(table.row("no such label").is_none());
            let mut size = 1;
            for name in table.columns() {
                let column = table.column(name);
                size += (0..=table.rows()).map(|row| 4 + table.text(row, column).map_or(0, str::len)).sum::<usize>();
            }
            Some(size)
        };
        damage(&sample(b'\t'), read);
        damage(b"2DA V2.0\r\nDEFAULT: 1\r\n a \"the cost\" c\r\n0 \"long sword\" 10 1.5\r\n1 axe ****\r\n", read);
    }
}
