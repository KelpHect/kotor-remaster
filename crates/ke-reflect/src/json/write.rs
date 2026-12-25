use std::fmt::Write as _;

use super::read::{can_be_null, has_text_form};
use super::{Json, JsonValue};
use crate::versions::{Reach, definitions};
use crate::{DecodeError, Decoder, Encoder, Fields, Kind, Reflect, Type};

/// Writes JSON piece by piece, with commas and line breaks in the right places.
///
/// Close every object and list with [`end`](Self::end), and give every value in an object a name first.
#[derive(Clone, Debug)]
pub struct JsonWriter {
    text: String,
    in_lines: bool,
    levels: Vec<Level>,
    after_name: bool,
}

#[derive(Clone, Copy, Debug)]
struct Level {
    end: char,
    in_lines: bool,
    is_empty: bool,
}

impl JsonWriter {
    /// Writes everything on one line.
    pub fn one_line() -> Self {
        Self { text: String::new(), in_lines: false, levels: Vec::new(), after_name: false }
    }

    /// Writes one field per line, and lists of simple values on one line.
    pub fn in_lines() -> Self {
        Self { in_lines: true, ..Self::one_line() }
    }

    /// Starts an object.
    pub fn object(&mut self) {
        self.open('{', '}', true);
    }

    /// Starts an object that stays on one line.
    pub fn short_object(&mut self) {
        self.open('{', '}', false);
    }

    /// Starts a list.
    pub fn list(&mut self) {
        self.open('[', ']', true);
    }

    /// Starts a list that stays on one line.
    pub fn short_list(&mut self) {
        self.open('[', ']', false);
    }

    /// Ends the last object or list that was started.
    pub fn end(&mut self) {
        let Some(level) = self.levels.pop() else { return };
        if level.in_lines && !level.is_empty {
            self.new_line();
        }
        self.text.push(level.end);
    }

    /// Names the next value in an object.
    pub fn name(&mut self, name: &str) {
        self.separate();
        self.quoted(name);
        self.text.push_str(": ");
        self.after_name = true;
    }

    /// Adds a text.
    pub fn text(&mut self, text: &str) {
        self.separate();
        self.quoted(text);
    }

    /// Adds a number, `true`, `false`, `null` or another piece of valid JSON as it is.
    pub fn raw(&mut self, json: &str) {
        self.separate();
        self.text.push_str(json);
    }

    /// Adds a piece that was read from another text.
    pub fn json(&mut self, json: &Json) {
        match &json.value {
            JsonValue::Null => self.raw("null"),
            JsonValue::Bool(value) => self.raw(if *value { "true" } else { "false" }),
            JsonValue::Number(number) => self.raw(number),
            JsonValue::Text(text) => self.text(text),
            JsonValue::List(items) => {
                self.list();
                items.iter().for_each(|item| self.json(item));
                self.end();
            }
            JsonValue::Object(members) => {
                self.object();
                for (name, member) in members {
                    self.name(name);
                    self.json(member);
                }
                self.end();
            }
        }
    }

    /// Adds a value of a described type.
    ///
    /// # Panics
    ///
    /// Panics when a type with its own implementation of `Reflect` describes itself wrongly.
    pub fn value<T: Reflect>(&mut self, value: &T) {
        let mut out = Encoder::new();
        value.encode(&mut out);
        self.encoded(T::describe(), &mut Decoder::new(out.as_bytes()));
    }

    /// Adds a value in its binary form, which `encode` has just written.
    pub(crate) fn encoded(&mut self, ty: &'static Type, input: &mut Decoder<'_>) {
        if let Err(error) = self.any(ty, input) {
            panic!("the description of a type in `{}` doesn't fit what it stores: {error}", ty.name);
        }
    }

    /// The finished text.
    pub fn finish(self) -> String {
        self.text
    }

    fn any(&mut self, ty: &'static Type, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        match &ty.kind {
            Kind::Bool => self.raw(if bool::decode(input)? { "true" } else { "false" }),
            Kind::Unsigned { bits: 8 } => self.display(input.byte()?),
            Kind::Signed { bits: 8 } => self.display(input.byte()?.cast_signed()),
            Kind::Unsigned { .. } => self.display(input.unsigned()?),
            Kind::Signed { .. } => self.display(input.signed()?),
            Kind::F32 => {
                let value = f32::decode(input)?;
                self.float(value.is_finite(), value.is_nan(), value > 0.0, format_args!("{value:?}"));
            }
            Kind::F64 => {
                let value = f64::decode(input)?;
                self.float(value.is_finite(), value.is_nan(), value > 0.0, format_args!("{value:?}"));
            }
            Kind::Text => self.text(input.text()?),
            Kind::Json => self.raw(input.text()?),
            Kind::Option(item) => match (bool::decode(input)?, can_be_null(item())) {
                (false, _) => self.raw("null"),
                (true, false) => self.any(item(), input)?,
                (true, true) => self.items(item(), 1, input)?,
            },
            Kind::List(item) | Kind::Set(item) => {
                let count = input.count()?;
                self.items(item(), count, input)?;
            }
            Kind::Array { item, length } => self.items(item(), *length, input)?,
            Kind::Map { key, value } => self.map(key(), value(), input)?,
            Kind::Struct(fields) => {
                if fields.named {
                    self.object();
                    self.members(fields, input)?;
                    self.end();
                } else {
                    self.unnamed(fields, input)?;
                }
            }
            Kind::Enum(variants) => {
                let (start, number) = (input.offset(), input.unsigned()?);
                let variant = usize::try_from(number).ok().and_then(|number| variants.get(number));
                let Some(variant) = variant else { return Err(input.no_variant(start, number)) };
                let fields = &variant.fields;
                if fields.stored.is_empty() {
                    self.text(variant.name);
                    return Ok(());
                }
                self.open('{', '}', !fields.stored.iter().all(|field| is_short((field.describe)())));
                self.name(variant.name);
                if fields.named {
                    self.open('{', '}', true);
                    self.members(fields, input)?;
                    self.end();
                } else {
                    self.unnamed(fields, input)?;
                }
                self.end();
            }
        }
        Ok(())
    }

    fn members(&mut self, fields: &Fields, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        for field in fields.stored {
            self.name(field.name);
            self.any((field.describe)(), input)?;
        }
        Ok(())
    }

    fn unnamed(&mut self, fields: &Fields, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        if let Some(field) = fields.transparent() {
            return self.any((field.describe)(), input);
        }
        self.open('[', ']', !fields.stored.iter().all(|field| is_short((field.describe)())));
        for field in fields.stored {
            self.any((field.describe)(), input)?;
        }
        self.end();
        Ok(())
    }

    fn items(&mut self, ty: &'static Type, count: usize, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        self.open('[', ']', !is_simple(ty));
        for _ in 0..count {
            self.any(ty, input)?;
        }
        self.end();
        Ok(())
    }

    fn map(&mut self, key: &'static Type, value: &'static Type, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        let count = input.count()?;
        let named = has_text_form(key);
        if named {
            self.object()
        } else {
            self.list()
        }
        for _ in 0..count {
            if named {
                let mut name = Self::one_line();
                name.any(key, input)?;
                let name = name.finish();
                self.separate();
                // A key that is a number needs quotes to be a name.
                let quote = if name.starts_with('"') { "" } else { "\"" };
                write!(self.text, "{quote}{name}{quote}: ").expect("writing to a string");
                self.after_name = true;
                self.any(value, input)?;
            } else {
                self.open('[', ']', !(is_short(key) && is_short(value)));
                self.any(key, input)?;
                self.any(value, input)?;
                self.end();
            }
        }
        self.end();
        Ok(())
    }

    fn display(&mut self, number: impl std::fmt::Display) {
        self.separate();
        write!(self.text, "{number}").expect("writing to a string");
    }

    /// JSON has no infinite numbers, so they become texts.
    fn float(&mut self, is_finite: bool, is_nan: bool, is_positive: bool, digits: std::fmt::Arguments<'_>) {
        match (is_finite, is_nan, is_positive) {
            (true, ..) => self.display(digits),
            (_, true, _) => self.text("NaN"),
            (.., true) => self.text("Infinity"),
            (.., false) => self.text("-Infinity"),
        }
    }

    fn open(&mut self, start: char, end: char, in_lines: bool) {
        self.separate();
        self.text.push(start);
        let in_lines = in_lines && self.in_lines && self.levels.iter().all(|level| level.in_lines);
        self.levels.push(Level { end, in_lines, is_empty: true });
    }

    /// Writes what stands between the last value and the next one.
    fn separate(&mut self) {
        if std::mem::take(&mut self.after_name) {
            return;
        }
        let Some(level) = self.levels.last_mut() else { return };
        let is_first = std::mem::replace(&mut level.is_empty, false);
        let in_lines = level.in_lines;
        if !is_first {
            self.text.push(',');
        }
        if in_lines {
            self.new_line();
        } else if !is_first {
            self.text.push(' ');
        }
    }

    fn new_line(&mut self) {
        self.text.push('\n');
        self.text.extend(std::iter::repeat_n("  ", self.levels.len()));
    }

    fn quoted(&mut self, text: &str) {
        self.text.push('"');
        for character in text.chars() {
            match character {
                '"' => self.text.push_str("\\\""),
                '\\' => self.text.push_str("\\\\"),
                '\n' => self.text.push_str("\\n"),
                '\r' => self.text.push_str("\\r"),
                '\t' => self.text.push_str("\\t"),
                ' '.. => self.text.push(character),
                _ => write!(self.text, "\\u{:04x}", u32::from(character)).expect("writing to a string"),
            }
        }
        self.text.push('"');
    }
}

/// A key as the name in an object, or as JSON when it can't be one.
pub(crate) fn key_name(ty: &'static Type, input: &mut Decoder<'_>) -> String {
    let mut out = JsonWriter::one_line();
    out.encoded(ty, input);
    let json = out.finish();
    let text = Json::parse(&json).ok().and_then(|json| json.as_text().map(str::to_owned));
    text.unwrap_or(json)
}

/// Writes the object of a struct with the head of a document before its fields.
pub(super) fn document(ty: &'static Type, input: &mut Decoder<'_>, out: &mut JsonWriter) {
    let Kind::Struct(fields) = &ty.kind else { panic!("a document needs a struct, and `{}` is none", ty.name) };
    assert!(fields.named, "a document needs named fields, and `{}` has none", ty.name);
    out.object();
    head(ty, out);
    if let Err(error) = out.members(fields, input) {
        panic!("the description of a type in `{}` doesn't fit what it stores: {error}", ty.name);
    }
    out.end();
}

/// The names that every document of a type starts with.
fn head(ty: &'static Type, out: &mut JsonWriter) {
    out.name("$type");
    out.text(ty.name);
    out.name("$versions");
    out.short_object();
    for (name, version) in head_versions(ty) {
        out.name(name);
        out.display(version);
    }
    out.end();
}

/// The versions that a document names: that of its own type, and those inside that are past their first.
pub(super) fn head_versions(ty: &'static Type) -> impl Iterator<Item = (&'static str, u32)> {
    let types = definitions(ty, Reach::Current).into_iter().map(|inside| (inside.name, inside.version));
    types.filter(move |(name, version)| *name == ty.name || *version > 1)
}

/// What to write at the start of a document.
pub(super) fn head_text(ty: &'static Type) -> String {
    let mut out = JsonWriter::one_line();
    out.object();
    head(ty, &mut out);
    let text = out.finish();
    format!("start with `{}`", text.trim_start_matches('{'))
}

/// Whether a value of the type fits on a line together with what it belongs to.
fn is_short(ty: &'static Type) -> bool {
    match &ty.kind {
        Kind::Option(item) => is_short(item()),
        Kind::Array { item, .. } => is_simple(item()),
        Kind::Struct(fields) if !fields.named => fields.stored.iter().all(|field| is_simple((field.describe)())),
        _ => is_simple(ty),
    }
}

/// Whether many values of the type go on one line: numbers, texts and names.
pub(super) fn is_simple(ty: &'static Type) -> bool {
    match &ty.kind {
        Kind::Bool | Kind::Unsigned { .. } | Kind::Signed { .. } | Kind::F32 | Kind::F64 | Kind::Text => true,
        Kind::Option(item) => is_simple(item()),
        Kind::List(_) | Kind::Set(_) | Kind::Array { .. } | Kind::Map { .. } | Kind::Json => false,
        Kind::Struct(fields) => fields.transparent().is_some_and(|field| is_simple((field.describe)())),
        Kind::Enum(variants) => variants.iter().all(|variant| variant.fields.stored.is_empty()),
    }
}
