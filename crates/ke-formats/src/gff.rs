//! GFF V3.2: templates, areas, conversations, interface layouts and most of a save are trees of named and typed values in
//! this format.

use std::collections::HashMap;
use std::{fmt, mem, slice};

use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::{Language, Reader, ResRef, Result};

const FORMAT: &str = "GFF";

/// How deep structs may lie in each other. The deepest file of the games has 8 levels.
const MAX_DEPTH: usize = 64;

const STRUCT: u32 = 14;
const LIST: u32 = 15;

/// A file: a tree of structs.
#[derive(Clone, Debug)]
pub struct Gff {
    /// What the file holds, in four letters such as `*b"UTC "`.
    pub kind: [u8; 4],
    /// The outermost struct.
    pub root: Struct,
    /// The tables of the file that was read. They have what the tree doesn't say: in which order the structs and fields
    /// were written, and the leftovers of lists that grew.
    tables: Tables,
}

/// A group of fields.
///
/// The typed getters, such as [`Struct::u8`], work like the original's (K1 0x00411a60 and following): a field that is
/// missing or has another type is `None`, because the original never converts one type into another. What it uses instead
/// depends on the field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Struct {
    /// A number whose meaning depends on the list the struct is in. The outermost struct has `u32::MAX`.
    pub id: u32,
    /// The fields in the order of the file. When a label occurs twice, the first one counts.
    pub fields: Vec<Field>,
}

/// A value and its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The name.
    pub label: Label,
    /// The value.
    pub value: Value,
}

/// The name of a field: 16 bytes, with regard to case. Longer names are cut off, as in the original.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Label([u8; 16]);

/// A value of one of the types of the format. Texts are the bytes of the file, in the code page of the game's language, so
/// that a file can be written back whatever its texts are.
#[derive(Clone, Debug, PartialEq)]
#[expect(missing_docs, reason = "named after their types")]
pub enum Value {
    U8(u8),
    I8(i8),
    U16(u16),
    I16(i16),
    U32(u32),
    I32(i32),
    U64(u64),
    I64(i64),
    F32(f32),
    F64(f64),
    /// Text for the program, such as a tag.
    String(Vec<u8>),
    /// The name of a resource.
    ResRef(Vec<u8>),
    /// Text for the player.
    LocString(LocString),
    Binary(Vec<u8>),
    Struct(Struct),
    List(Vec<Struct>),
    /// A rotation: w, x, y, z.
    Quat([f32; 4]),
    Vec3(Vec3),
    /// A place in the table of all texts.
    StrRef(u32),
}

/// Whether a text is by or about a man or a woman, which some languages tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Gender {
    Male,
    Female,
}

/// Text for the player: a place in the table of all texts, and texts of its own in one or more languages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
pub struct LocString {
    /// The place in the table.
    pub strref: Option<u32>,
    /// Its own texts. The number is twice the language, plus one for a text about a woman.
    pub texts: Vec<(u32, Vec<u8>)>,
}

impl Gff {
    /// A new file.
    pub fn new(kind: [u8; 4], root: Struct) -> Self {
        Self { kind, root, tables: Tables::default() }
    }

    /// Reads a file.
    ///
    /// # Errors
    ///
    /// Fails when it isn't GFF V3.2 or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let (kind, tables, mut sections) = Self::open(bytes)?;
        let root = sections.read_struct(&tables, 0, 0)?;
        Ok(Self { kind, root, tables })
    }

    /// Reads only the fields of the outermost struct with these labels, and everything in them. For a large file of which
    /// somebody needs next to nothing this is much faster.
    ///
    /// # Errors
    ///
    /// Fails when it isn't GFF V3.2, or is damaged in a place that this reads.
    pub fn read_fields(bytes: &[u8], labels: &[&str]) -> Result<Struct> {
        let (_, tables, mut sections) = Self::open(bytes)?;
        let rows = tables.fields_of(0).ok_or_else(|| sections.structs.error("the fields are outside their section"))?;
        let mut root = Struct::new(tables.structs.first().map_or(u32::MAX, |[id, ..]| *id));
        for row in rows {
            let [_, label, _] = *tables.fields.get(*row as usize).unwrap_or(&[0, u32::MAX, 0]);
            let label = item(&sections.labels, label, 16)?.array()?;
            if labels.iter().any(|wanted| Label::new(wanted).0 == label) {
                root.fields.push(sections.read_field(&tables, *row, 0)?);
            }
        }
        Ok(root)
    }

    /// The kind, the tables and the sections of a file.
    fn open(bytes: &[u8]) -> Result<([u8; 4], Tables, Sections<'_>)> {
        let mut header = Reader::new(FORMAT, bytes);
        let kind = header.array()?;
        let version = header.clone();
        if header.array()? != *b"V3.2" {
            return Err(version.error("not version V3.2"));
        }
        let mut section = |item_size: usize| {
            let place = header.clone();
            let (start, items) = (header.u32()? as usize, header.u32()? as usize);
            let end = start.saturating_add(items.saturating_mul(item_size));
            match bytes.get(..end) {
                Some(bytes) => Reader::new(FORMAT, bytes).at(start),
                None => Err(place.error(format!("a section ends at byte {end} of {}", bytes.len()))),
            }
        };
        let (structs, fields) = (section(12)?, section(12)?);
        let (labels, data) = (section(16)?, section(1)?);
        let tables = Tables {
            structs: words(&structs)?.as_chunks().0.to_vec(),
            fields: words(&fields)?.as_chunks().0.to_vec(),
            field_indices: words(&section(1)?)?,
            list_indices: words(&section(1)?)?,
        };
        let sections = Sections {
            structs,
            fields,
            labels,
            data,
            unread_structs: vec![true; tables.structs.len()],
            unread_fields: vec![true; tables.fields.len()],
            data_read: 0,
        };
        Ok((kind, tables, sections))
    }

    /// Writes the file. While only values have changed, everything stays in its place, so that a file comes out as it was
    /// read. A tree with other structs or fields is written the way the original does it, down to the leftovers of lists
    /// that grew.
    pub fn write(&self) -> Vec<u8> {
        Writer::in_place(&self.tables, &self.root).unwrap_or_else(|| Writer::anew(&self.root)).finish(self.kind)
    }
}

/// The tables of a file. A place is counted in bytes.
#[derive(Clone, Debug, Default)]
struct Tables {
    /// For every struct its number, the place of the rows of its fields, and how many there are. A single row stands here
    /// itself.
    structs: Vec<[u32; 3]>,
    /// For every field its type, the row of its label, and its value or the place of it.
    fields: Vec<[u32; 3]>,
    field_indices: Vec<u32>,
    /// Lists: how many structs, and their rows.
    list_indices: Vec<u32>,
}

impl Tables {
    /// The rows of the fields in a struct.
    fn fields_of(&self, structure: u32) -> Option<&[u32]> {
        let [_, place, count] = self.structs.get(structure as usize)?;
        match count {
            0 => Some(&[]),
            1 => Some(slice::from_ref(place)),
            _ => Some(words_at(&self.field_indices, *place)?.get(..*count as usize)?),
        }
    }

    /// The rows of the structs in a list.
    fn list(&self, place: u32) -> Option<&[u32]> {
        let (count, rows) = words_at(&self.list_indices, place)?.split_first()?;
        rows.get(..*count as usize)
    }
}

/// The words from a place in bytes on.
fn words_at(words: &[u32], place: u32) -> Option<&[u32]> {
    words.get(place as usize / 4..).filter(|_| place.is_multiple_of(4))
}

fn words(section: &Reader) -> Result<Vec<u32>> {
    let words = section.clone().bytes(section.remaining())?.as_chunks().0;
    Ok(words.iter().map(|word| u32::from_le_bytes(*word)).collect())
}

/// The sections of a file while it is read. Every struct, field and byte of data can be used once: that is so in all files
/// of the games, and it keeps a small damaged file from growing into an endless or huge tree.
struct Sections<'a> {
    structs: Reader<'a>,
    fields: Reader<'a>,
    labels: Reader<'a>,
    data: Reader<'a>,
    unread_structs: Vec<bool>,
    unread_fields: Vec<bool>,
    data_read: usize,
}

/// The place of an item in a section.
fn item<'a>(section: &Reader<'a>, index: u32, size: usize) -> Result<Reader<'a>> {
    section.at(section.offset() + index as usize * size)
}

impl Sections<'_> {
    fn read_struct(&mut self, tables: &Tables, index: u32, depth: usize) -> Result<Struct> {
        let row = item(&self.structs, index, 12)?;
        match self.unread_structs.get_mut(index as usize) {
            Some(unread @ true) if depth < MAX_DEPTH => *unread = false,
            Some(true) => return Err(row.error("the structs lie too deep in each other")),
            Some(false) => return Err(row.error("the struct is used twice")),
            None => return Err(row.error("the struct is outside its section")),
        }
        let rows = tables.fields_of(index).ok_or_else(|| row.error("the fields are outside their section"))?;
        let fields = rows.iter().map(|row| self.read_field(tables, *row, depth)).collect::<Result<_>>()?;
        Ok(Struct { id: tables.structs[index as usize][0], fields })
    }

    fn read_field(&mut self, tables: &Tables, index: u32, depth: usize) -> Result<Field> {
        let row = item(&self.fields, index, 12)?;
        match self.unread_fields.get_mut(index as usize) {
            Some(unread @ true) => *unread = false,
            Some(false) => return Err(row.error("the field is used twice")),
            None => return Err(row.error("the field is outside its section")),
        }
        let [kind, label, value] = tables.fields[index as usize];
        let label = Label(item(&self.labels, label, 16)?.array()?);
        let value = match kind {
            0 => Value::U8(value as u8),
            1 => Value::I8(value as i8),
            2 => Value::U16(value as u16),
            3 => Value::I16(value as i16),
            4 => Value::U32(value),
            5 => Value::I32(value as i32),
            8 => Value::F32(f32::from_bits(value)),
            STRUCT => Value::Struct(self.read_struct(tables, value, depth + 1)?),
            LIST => {
                let list = tables.list(value).ok_or_else(|| row.error("the list is outside its section"))?;
                let list = list.iter().map(|index| self.read_struct(tables, *index, depth + 1));
                Value::List(list.collect::<Result<_>>()?)
            }
            18 => Value::StrRef(value),
            _ => {
                let mut data = item(&self.data, value, 1)?;
                let start = data.offset();
                let value = match kind {
                    6 => Value::U64(data.u64()?),
                    7 => Value::I64(data.i64()?),
                    9 => Value::F64(data.f64()?),
                    10 => Value::String(sized(&mut data)?),
                    11 => {
                        let length = data.u8()?;
                        Value::ResRef(data.bytes(length.into())?.to_vec())
                    }
                    12 => Value::LocString(read_loc_string(&mut data)?),
                    13 => Value::Binary(sized(&mut data)?),
                    16 => Value::Quat([data.f32()?, data.f32()?, data.f32()?, data.f32()?]),
                    17 => Value::Vec3(data.vec3()?),
                    _ => return Err(row.error(format!("the field has the unknown type {kind}"))),
                };
                self.data_read += data.offset() - start;
                if self.data_read > self.data.remaining() {
                    return Err(row.error("the field uses data of another field"));
                }
                value
            }
        };
        Ok(Field { label, value })
    }
}

fn sized(data: &mut Reader) -> Result<Vec<u8>> {
    let length = data.count(1)?;
    Ok(data.bytes(length)?.to_vec())
}

fn read_loc_string(data: &mut Reader) -> Result<LocString> {
    let start = data.clone();
    let end = data.count(1)? + data.offset();
    let strref = Some(data.u32()?).filter(|strref| *strref != u32::MAX);
    let count = data.count(8)?;
    let texts = (0..count).map(|_| Ok((data.u32()?, sized(data)?))).collect::<Result<_>>()?;
    if data.offset() != end {
        return Err(start.error("the lengths of a localized text contradict each other"));
    }
    Ok(LocString { strref, texts })
}

impl LocString {
    /// Its own text in a language, which the original prefers to the one in the table (K1 0x005ea050). English has no texts
    /// of its own for women. An empty text doesn't count.
    pub fn text(&self, language: Language, gender: Gender) -> Option<&[u8]> {
        let wanted = language.0.wrapping_mul(2) | u32::from(gender == Gender::Female);
        let english = |id: u32| if id < 2 { 0 } else { id };
        let (_, text) = self.texts.iter().rfind(|(id, _)| english(*id) == english(wanted))?;
        (!text.is_empty()).then_some(text)
    }
}

impl Struct {
    /// An empty struct.
    pub fn new(id: u32) -> Self {
        Self { id, fields: Vec::new() }
    }

    /// The value of a field, whatever its type is.
    pub fn get(&self, label: &str) -> Option<&Value> {
        self.typed(label, Some)
    }

    /// The value of a field, to change it.
    pub fn get_mut(&mut self, label: &str) -> Option<&mut Value> {
        let label = Label::new(label);
        self.fields.iter_mut().find(|field| field.label == label).map(|field| &mut field.value)
    }

    /// Changes a field, or adds it after the others.
    pub fn set(&mut self, label: &str, value: Value) {
        match self.get_mut(label) {
            Some(old) => *old = value,
            None => self.fields.push(Field { label: Label::new(label), value }),
        }
    }

    /// The text of a field, in the code page of the game's language.
    pub fn string(&self, label: &str) -> Option<&[u8]> {
        self.typed(label, |value| if let Value::String(value) = value { Some(value.as_slice()) } else { None })
    }

    /// The name of a resource. The original looks at the first 16 bytes only (K1 0x00405ef0).
    pub fn resref(&self, label: &str) -> Option<ResRef> {
        self.typed(label, |value| if let Value::ResRef(value) = value { Some(value) } else { None })
            .and_then(|value| ResRef::from_bytes(&value[..value.len().min(16)]))
    }

    /// Text for the player.
    pub fn loc_string(&self, label: &str) -> Option<&LocString> {
        self.typed(label, |value| if let Value::LocString(value) = value { Some(value) } else { None })
    }

    /// Bytes without a type.
    pub fn binary(&self, label: &str) -> Option<&[u8]> {
        self.typed(label, |value| if let Value::Binary(value) = value { Some(value.as_slice()) } else { None })
    }

    /// The struct in a field.
    pub fn structure(&self, label: &str) -> Option<&Self> {
        self.typed(label, |value| if let Value::Struct(value) = value { Some(value) } else { None })
    }

    /// The elements of a list. A list that is missing has none.
    pub fn list(&self, label: &str) -> &[Self] {
        self.typed(label, |value| if let Value::List(value) = value { Some(value.as_slice()) } else { None })
            .unwrap_or_default()
    }

    /// A rotation: w, x, y, z.
    pub fn quat(&self, label: &str) -> Option<[f32; 4]> {
        self.typed(label, |value| if let Value::Quat(value) = value { Some(*value) } else { None })
    }

    /// Three numbers.
    pub fn vec3(&self, label: &str) -> Option<Vec3> {
        self.typed(label, |value| if let Value::Vec3(value) = value { Some(*value) } else { None })
    }

    fn typed<'a, T>(&'a self, label: &str, of_type: impl FnOnce(&'a Value) -> Option<T>) -> Option<T> {
        let label = Label::new(label);
        let value = self.fields.iter().find(|field| field.label == label).map(|field| &field.value);
        let typed = value.and_then(of_type);
        #[cfg(test)]
        asked::note(self, label, value.is_some() && typed.is_none());
        typed
    }
}

/// Which fields a view asks for, for the tests of the views.
#[cfg(test)]
pub(crate) mod asked {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::{Label, Struct};

    thread_local! {
        /// For every struct and label that was asked for, whether the field has another type than it was asked for.
        static ASKED: RefCell<Option<HashMap<(*const Struct, Label), bool>>> = const { RefCell::new(None) };
    }

    pub(super) fn note(from: &Struct, label: Label, is_other_type: bool) {
        ASKED.with_borrow_mut(|asked| {
            if let Some(asked) = asked {
                // Some fields are asked for as one type and then as another.
                let entry = asked.entry((std::ptr::from_ref(from), label)).or_insert(is_other_type);
                *entry &= is_other_type;
            }
        });
    }

    /// What `read` asks for.
    pub(crate) fn during(read: impl FnOnce()) -> HashMap<(*const Struct, Label), bool> {
        ASKED.set(Some(HashMap::new()));
        read();
        ASKED.take().unwrap_or_default()
    }
}

macro_rules! numbers {
    ($($name:ident $variant:ident)+) => {
        impl Struct {
            $(
                #[doc = concat!("The number in a field of the type `", stringify!($name), "`.")]
                pub fn $name(&self, label: &str) -> Option<$name> {
                    self.typed(label, |value| if let Value::$variant(value) = value { Some(*value) } else { None })
                }
            )+
        }
    };
}

numbers! { u8 U8 i8 I8 u16 U16 i16 I16 u32 U32 i32 I32 u64 U64 i64 I64 f32 F32 f64 F64 }

impl Label {
    /// The label `name`, cut off after 16 bytes.
    pub fn new(name: &str) -> Self {
        let mut label = [0; 16];
        let length = name.len().min(16);
        label[..length].copy_from_slice(&name.as_bytes()[..length]);
        Self(label)
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let length = self.0.iter().position(|byte| *byte == 0).unwrap_or(self.0.len());
        f.pad(&String::from_utf8_lossy(&self.0[..length]))
    }
}

impl fmt::Debug for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// The sections of a file while it is written.
#[derive(Default)]
struct Writer {
    tables: Tables,
    labels: Vec<Label>,
    label_rows: HashMap<Label, u32>,
    data: Vec<u8>,
    /// How many words of `field_indices` and of `list_indices` are leftovers.
    unused: [usize; 2],
}

impl Writer {
    /// Puts the values of a tree in the places of the file it was read from. `None` when they don't fit any more.
    fn in_place(tables: &Tables, root: &Struct) -> Option<Self> {
        let mut writer = Self { tables: tables.clone(), ..Self::default() };
        let mut fields = vec![None; tables.fields.len()];
        place(tables, 0, root, &mut writer.tables.structs, &mut fields)?;
        for (row, field) in fields.into_iter().enumerate() {
            let field: &Field = field?;
            let label = writer.label(field.label);
            let (kind, value) = writer.value(&field.value);
            let [.., place] = tables.fields[row];
            writer.tables.fields[row] = [kind, label, value.unwrap_or(place)];
        }
        Some(writer)
    }

    /// Writes a tree in the order of the original, which goes from every field straight into the structs in it.
    fn anew(root: &Struct) -> Self {
        let mut writer = Self::default();
        writer.add_struct(root);
        writer.pack();
        writer
    }

    fn add_struct(&mut self, structure: &Struct) -> u32 {
        let row = self.tables.structs.len();
        self.tables.structs.push([structure.id, u32::MAX, 0]);
        for field in &structure.fields {
            let field_row = self.tables.fields.len();
            self.add_row(row, field_row as u32);
            let label = self.label(field.label);
            let (kind, value) = self.value(&field.value);
            self.tables.fields.push([kind, label, value.unwrap_or(u32::MAX)]);
            match &field.value {
                Value::Struct(child) => self.tables.fields[field_row][2] = self.add_struct(child),
                Value::List(children) => self.add_list(field_row, children),
                _ => {}
            }
        }
        row as u32
    }

    /// Adds the row of a field to a struct (K1 0x00411730).
    fn add_row(&mut self, structure: usize, row: u32) {
        let [_, place, count] = &mut self.tables.structs[structure];
        let indices = &mut self.tables.field_indices;
        *place = match *count {
            0 => row,
            1 => {
                indices.extend([*place, row]);
                indices.len() as u32 * 4 - 8
            }
            _ => grow(indices, &mut self.unused[0], *place, *count, row),
        };
        *count += 1;
    }

    fn add_list(&mut self, field: usize, structs: &[Struct]) {
        self.tables.fields[field][2] = self.tables.list_indices.len() as u32 * 4;
        self.tables.list_indices.push(0);
        for (count, structure) in (1..).zip(structs) {
            let row = self.tables.structs.len() as u32;
            let place = &mut self.tables.fields[field][2];
            *place = grow(&mut self.tables.list_indices, &mut self.unused[1], *place, count, row);
            self.tables.list_indices[*place as usize / 4] = count;
            self.add_struct(structure);
        }
    }

    fn label(&mut self, label: Label) -> u32 {
        *self.label_rows.entry(label).or_insert_with(|| {
            self.labels.push(label);
            self.labels.len() as u32 - 1
        })
    }

    /// The type of a value, and what the row of its field says about it. What doesn't fit into the row goes into the data.
    /// The place of a struct or list isn't known here.
    fn value(&mut self, value: &Value) -> (u32, Option<u32>) {
        let start = self.data.len() as u32;
        let kind = match value {
            Value::U8(value) => return (0, Some((*value).into())),
            Value::I8(value) => return (1, Some(i32::from(*value) as u32)),
            Value::U16(value) => return (2, Some((*value).into())),
            Value::I16(value) => return (3, Some(i32::from(*value) as u32)),
            Value::U32(value) => return (4, Some(*value)),
            Value::I32(value) => return (5, Some(*value as u32)),
            Value::F32(value) => return (8, Some(value.to_bits())),
            Value::Struct(_) => return (STRUCT, None),
            Value::List(_) => return (LIST, None),
            Value::StrRef(value) => return (18, Some(*value)),
            Value::U64(value) => {
                self.data.extend(value.to_le_bytes());
                6
            }
            Value::I64(value) => {
                self.data.extend(value.to_le_bytes());
                7
            }
            Value::F64(value) => {
                self.data.extend(value.to_le_bytes());
                9
            }
            Value::String(value) => {
                self.sized(value);
                10
            }
            Value::ResRef(value) => {
                let value = &value[..value.len().min(255)];
                self.data.push(value.len() as u8);
                self.data.extend(value);
                11
            }
            Value::LocString(value) => {
                let length = 8 + value.texts.iter().map(|(_, text)| 8 + text.len()).sum::<usize>();
                self.data.extend((length as u32).to_le_bytes());
                self.data.extend(value.strref.unwrap_or(u32::MAX).to_le_bytes());
                self.data.extend((value.texts.len() as u32).to_le_bytes());
                for (id, text) in &value.texts {
                    self.data.extend(id.to_le_bytes());
                    self.sized(text);
                }
                12
            }
            Value::Binary(value) => {
                self.sized(value);
                13
            }
            Value::Quat(value) => {
                self.data.extend(value.iter().flat_map(|number| number.to_le_bytes()));
                16
            }
            Value::Vec3(value) => {
                self.data.extend(value.to_array().iter().flat_map(|number| number.to_le_bytes()));
                17
            }
        };
        (kind, Some(start))
    }

    fn sized(&mut self, bytes: &[u8]) {
        self.data.extend((bytes.len() as u32).to_le_bytes());
        self.data.extend(bytes);
    }

    /// Takes the leftovers out when they are at least a hundredth of the file (K1 0x00412db0).
    fn pack(&mut self) {
        if 400 * self.unused.iter().sum::<usize>() < self.size() {
            return;
        }
        if self.unused[0] > 0 {
            let old = mem::take(&mut self.tables.field_indices);
            for [_, place, count] in self.tables.structs.iter_mut().filter(|[.., count]| *count > 1) {
                let start = *place as usize / 4;
                *place = self.tables.field_indices.len() as u32 * 4;
                self.tables.field_indices.extend(&old[start..start + *count as usize]);
            }
        }
        if self.unused[1] > 0 {
            let old = mem::take(&mut self.tables.list_indices);
            for [.., place] in self.tables.fields.iter_mut().filter(|[kind, ..]| *kind == LIST) {
                let start = *place as usize / 4;
                *place = self.tables.list_indices.len() as u32 * 4;
                self.tables.list_indices.extend(&old[start..=start + old[start] as usize]);
            }
        }
    }

    /// How many items each section has, and their size.
    fn sections(&self) -> [(usize, usize); 6] {
        [
            (self.tables.structs.len(), 12),
            (self.tables.fields.len(), 12),
            (self.labels.len(), 16),
            (self.data.len(), 1),
            (self.tables.field_indices.len() * 4, 1),
            (self.tables.list_indices.len() * 4, 1),
        ]
    }

    fn size(&self) -> usize {
        56 + self.sections().iter().map(|(items, size)| items * size).sum::<usize>()
    }

    fn finish(self, kind: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.size());
        bytes.extend(kind);
        bytes.extend(b"V3.2");
        let mut start = 56;
        for (items, size) in self.sections() {
            bytes.extend((start as u32).to_le_bytes());
            bytes.extend((items as u32).to_le_bytes());
            start += items * size;
        }
        let rows = self.tables.structs.iter().chain(&self.tables.fields).flatten();
        bytes.extend(rows.flat_map(|word| word.to_le_bytes()));
        bytes.extend(self.labels.iter().flat_map(|label| label.0));
        bytes.extend(&self.data);
        let indices = self.tables.field_indices.iter().chain(&self.tables.list_indices);
        bytes.extend(indices.flat_map(|word| word.to_le_bytes()));
        bytes
    }
}

/// Finds the rows of the fields in a struct, and sets the numbers of the structs. `None` when the tree has another shape than
/// the file.
fn place<'a>(
    tables: &Tables,
    row: u32,
    structure: &'a Struct,
    structs: &mut [[u32; 3]],
    fields: &mut [Option<&'a Field>],
) -> Option<()> {
    let rows = tables.fields_of(row)?;
    if rows.len() != structure.fields.len() {
        return None;
    }
    structs[row as usize][0] = structure.id;
    for (row, field) in rows.iter().zip(&structure.fields) {
        fields[*row as usize] = Some(field);
        let [kind, _, value] = &tables.fields[*row as usize];
        let (rows, children) = match (*kind, &field.value) {
            (STRUCT, Value::Struct(child)) => (slice::from_ref(value), slice::from_ref(child)),
            (LIST, Value::List(children)) => (tables.list(*value)?, children.as_slice()),
            (STRUCT | LIST, _) | (_, Value::Struct(_) | Value::List(_)) => return None,
            _ => continue,
        };
        if rows.len() != children.len() {
            return None;
        }
        for (row, child) in rows.iter().zip(children) {
            place(tables, *row, child, structs, fields)?;
        }
    }
    Some(())
}

/// Adds a word to the array of `length` words at `place`, and returns the place it has then. The last array grows where it
/// is. Any other moves to the end, and its old words stay in the file as leftovers (K1 0x00411020 and 0x004110f0).
fn grow(words: &mut Vec<u32>, unused: &mut usize, place: u32, length: u32, word: u32) -> u32 {
    let (start, length) = (place as usize / 4, length as usize);
    let mut place = place;
    if start + length != words.len() {
        place = words.len() as u32 * 4;
        words.extend_from_within(start..start + length);
        *unused += length;
    }
    words.push(word);
    place
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    fn structure(id: u32, fields: Vec<(&str, Value)>) -> Struct {
        let fields = fields.into_iter().map(|(label, value)| Field { label: Label::new(label), value }).collect();
        Struct { id, fields }
    }

    fn every_type() -> Struct {
        structure(
            u32::MAX,
            vec![
                ("Byte", Value::U8(200)),
                ("Char", Value::I8(-2)),
                ("Word", Value::U16(60000)),
                ("Short", Value::I16(-3)),
                ("Dword", Value::U32(4_000_000_000)),
                ("Int", Value::I32(-4)),
                ("Dword64", Value::U64(1 << 40)),
                ("Int64", Value::I64(-1 << 40)),
                ("Float", Value::F32(0.1)),
                ("Double", Value::F64(0.1)),
                ("String", Value::String(b"caf\xe9".to_vec())),
                ("ResRef", Value::ResRef(b"N_Commoner".to_vec())),
                (
                    "Name",
                    Value::LocString(LocString { strref: Some(7), texts: vec![(0, b"Trask".to_vec()), (5, vec![])] }),
                ),
                ("Void", Value::Binary(vec![1, 2, 3])),
                ("Struct", Value::Struct(structure(3, vec![("Byte", Value::U8(1))]))),
                (
                    "List",
                    Value::List(vec![
                        structure(0, vec![]),
                        structure(1, vec![("A", Value::U8(1)), ("B", Value::U8(2))]),
                    ]),
                ),
                ("Rotation", Value::Quat([1.0, 0.0, -0.0, 0.5])),
                ("Position", Value::Vec3(Vec3::new(1.0, 2.0, 3.0))),
                ("StrRef", Value::StrRef(9)),
            ],
        )
    }

    #[test]
    fn every_type_survives_writing_and_reading() -> Result<()> {
        let bytes = Gff::new(*b"UTC ", every_type()).write();
        let gff = Gff::read(&bytes)?;
        assert_eq!((gff.kind, &gff.root), (*b"UTC ", &every_type()));
        assert_eq!(gff.write(), bytes);
        Ok(())
    }

    #[test]
    fn some_fields_can_be_read_alone() -> Result<()> {
        let bytes = Gff::new(*b"UTC ", every_type()).write();
        let part = Gff::read_fields(&bytes, &["List", "ResRef", "Nothing"])?;
        let whole = every_type();
        assert_eq!((part.id, part.fields.len()), (whole.id, 2));
        assert_eq!((part.get("ResRef"), part.list("List")), (whole.get("ResRef"), whole.list("List")));
        damage(&bytes, |bytes| Gff::read_fields(bytes, &["List", "Name"]).ok().map(|part| part.fields.len() * 1000));
        Ok(())
    }

    #[test]
    fn typed_access() {
        let root = every_type();
        assert_eq!(root.u8("Byte"), Some(200));
        assert_eq!(root.i32("Int"), Some(-4));
        assert_eq!(root.f32("Float"), Some(0.1));
        assert_eq!(root.string("String"), Some(&b"caf\xe9"[..]));
        assert_eq!(root.resref("ResRef"), ResRef::new("n_commoner"));
        assert_eq!(root.structure("Struct").and_then(|child| child.u8("Byte")), Some(1));
        assert_eq!(root.list("List").len(), 2);

        assert_eq!(root.i32("Byte"), None, "the original doesn't turn one type into another");
        assert_eq!(root.u8("byte"), None, "labels have a case");
        assert_eq!(root.list("Byte"), &[], "not a list");
        assert_eq!(root.list("Missing"), &[]);
    }

    #[test]
    fn the_first_field_of_a_label_counts() {
        let mut root = structure(0, vec![("A", Value::U8(1)), ("B", Value::U8(2)), ("A", Value::U8(3))]);
        root.set("A", Value::U8(4));
        root.set("C", Value::U8(5));
        assert_eq!(["A", "B", "C"].map(|label| root.u8(label)), [Some(4), Some(2), Some(5)]);
        assert_eq!(root.fields.len(), 4);
        let long = structure(0, vec![("ABCDEFGHIJKLMNOPQ", Value::U8(1))]);
        assert_eq!(long.u8("ABCDEFGHIJKLMNOPxyz"), Some(1), "16 letters count");
    }

    #[test]
    fn own_texts_of_a_localized_string() {
        let texts = vec![(1, b"a".to_vec()), (2, b"b".to_vec()), (3, b"c".to_vec()), (4, vec![]), (3, b"d".to_vec())];
        let string = LocString { strref: None, texts };
        let text = |language, gender| string.text(language, gender);
        assert_eq!(text(Language::ENGLISH, Gender::Male), Some(&b"a"[..]), "English doesn't tell men and women apart");
        assert_eq!(text(Language::FRENCH, Gender::Male), Some(&b"b"[..]));
        assert_eq!(text(Language::FRENCH, Gender::Female), Some(&b"d"[..]), "the last one counts");
        assert_eq!(text(Language::GERMAN, Gender::Male), None, "an empty text is none");
        assert_eq!(text(Language::POLISH, Gender::Male), None);
    }

    /// The rows of the field indices and lists in a file, as words.
    fn indices(bytes: &[u8]) -> (Vec<u32>, Vec<u32>) {
        let gff = Gff::read(bytes).expect("a whole file");
        (gff.tables.field_indices, gff.tables.list_indices)
    }

    /// A list grows with every struct, and in between the struct's own list was added behind it. The expected rows follow
    /// from K1 0x00411020 (fields) and 0x004110f0 (lists).
    #[test]
    fn a_list_that_grows_leaves_its_old_rows() {
        let child = |id| structure(id, vec![("Own", Value::List(vec![])), ("Id", Value::U8(id as u8))]);
        let tree = |text| {
            let text = Value::String(vec![b'x'; text]);
            structure(
                u32::MAX,
                vec![("Text", text), ("List", Value::List(vec![child(1), child(2)])), ("End", Value::U8(0))],
            )
        };
        let (fields, lists) = indices(&Gff::new(*b"GFF ", tree(10_000)).write());
        assert_eq!(lists, [1, 1, 0, 2, 1, 2, 0], "one struct and its list; two structs, moved to the end, and a list");
        assert_eq!(fields, [0, 1, 2, 3, 4, 5, 0, 1, 6], "the outermost struct got its third field last");

        let (fields, lists) = indices(&Gff::new(*b"GFF ", tree(10)).write());
        assert_eq!(
            lists,
            [2, 1, 2, 0, 0],
            "a small file is packed, because the leftovers are more than a hundredth of it"
        );
        assert_eq!(fields, [0, 1, 6, 2, 3, 4, 5]);
    }

    #[test]
    fn a_changed_value_leaves_everything_else_in_its_place() -> Result<()> {
        // Two structs in one list, written one after the other: the first field of each, then the second of each.
        let mut bytes = Gff::new(
            *b"GFF ",
            structure(
                0,
                vec![(
                    "L",
                    Value::List(vec![
                        structure(1, vec![("A", Value::U8(1)), ("B", Value::U8(2))]),
                        structure(2, vec![("A", Value::U8(3)), ("B", Value::U8(4))]),
                    ]),
                )],
            ),
        )
        .write();
        let fields = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize;
        let indices = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
        for offset in 0..12 {
            bytes.swap(fields + 2 * 12 + offset, fields + 3 * 12 + offset);
        }
        bytes.swap(indices + 4, indices + 8);

        let mut gff = Gff::read(&bytes)?;
        assert_eq!(gff.root.list("L")[1].u8("A"), Some(3));
        assert_eq!(gff.write(), bytes);

        let Some(Value::List(list)) = gff.root.get_mut("L") else { panic!("the list is there") };
        list[1].set("B", Value::U8(9));
        bytes[fields + 4 * 12 + 8] = 9;
        assert_eq!(gff.write(), bytes);

        let Some(Value::List(list)) = gff.root.get_mut("L") else { panic!("the list is there") };
        list[1].set("C", Value::U8(9));
        assert_eq!(gff.write(), Gff::new(gff.kind, gff.root.clone()).write(), "a new field: the file is written anew");
        assert_eq!(Gff::read(&gff.write())?.root, gff.root);
        Ok(())
    }

    #[test]
    fn refuses_files_that_would_grow_without_end() {
        let own_child = Gff::new(*b"GFF ", structure(0, vec![("S", Value::Struct(structure(1, vec![])))])).write();
        let mut bytes = own_child.clone();
        let field = 56 + 2 * 12;
        bytes[field + 8] = 0;
        let error = Gff::read(&bytes).expect_err("a struct that contains itself");
        assert_eq!(error.to_string(), "GFF, byte 56: the struct is used twice");

        let mut deep = Struct::new(0);
        for _ in 0..200 {
            deep = structure(0, vec![("S", Value::Struct(deep))]);
        }
        assert!(Gff::read(&Gff::new(*b"GFF ", deep).write()).is_err(), "200 structs in each other");
    }

    /// Read at the place, the words are one thing; read as rows of words, another. The two must not get mixed up.
    #[test]
    fn refuses_places_between_two_words() {
        let bytes =
            Gff::new(*b"GFF ", structure(0, vec![("A", Value::U8(1)), ("B", Value::U8(1)), ("C", Value::U8(1))]))
                .write();
        let mut odd = bytes.clone();
        odd[56 + 4] = 1;
        odd[56 + 8] = 2;
        assert_eq!(Gff::read(&odd).expect_err("odd").to_string(), "GFF, byte 56: the fields are outside their section");
    }

    #[test]
    fn refuses_other_and_cut_off_files() {
        assert!(Gff::read(b"UTC V3.3").is_err());
        let bytes = Gff::new(*b"UTC ", every_type()).write();
        for length in 0..bytes.len() {
            assert!(Gff::read(&bytes[..length]).is_err(), "cut off after {length} bytes");
        }
    }

    #[test]
    fn survives_damage() {
        damage(&Gff::new(*b"UTC ", every_type()).write(), |bytes| {
            let gff = Gff::read(bytes).ok()?;
            let written = gff.write();
            let again = Gff::read(&written).expect("what was written can be read");
            assert_eq!(again.write(), written);
            Some(written.len())
        });
    }
}
