use std::str::FromStr;

use super::parse::is_number;
use super::{Json, JsonError, JsonValue, JsonWriter, Problem};
use crate::path::Step;
use crate::versions::Versions;
use crate::{Decoder, Encoder, Field, Fields, Kind, Limits, Reflect, Type, Variant};

/// Problems to collect. A text with more of them is of another kind altogether.
const MOST_PROBLEMS: usize = 50;

/// Reads a value in two steps: the description turns the JSON into the binary form, and the type reads that.
pub(super) fn value<T: Reflect>(json: &Json, versions: &Versions) -> Result<T, JsonError> {
    let bytes = encode(T::describe(), Limits::default(), "", json, versions)?;
    T::decode(&mut Decoder::with_versions(&bytes, &versions.older)).map_err(|error| {
        // The type refused what its description allows, such as a name that is too long.
        let mut reader = Reader::new(versions);
        reader.wanted = Some((error.offset, Problem { line: json.line, path: String::new(), text: String::new() }));
        reader.value(T::describe(), &Limited::default(), json, &mut Encoder::new());
        let (_, problem) = reader.wanted.expect("it was just set");
        Problem { text: error.problem.into_owned(), ..problem }.into()
    })
}

/// The binary form of a value that stands in JSON.
pub(crate) fn encode(
    ty: &'static Type,
    limits: Limits,
    unit: &'static str,
    json: &Json,
    versions: &Versions,
) -> Result<Vec<u8>, JsonError> {
    let mut reader = Reader::new(versions);
    let mut out = Encoder::new();
    reader.value(ty, &Limited { limits, unit }, json, &mut out);
    if reader.problems.is_empty() { Ok(out.into_bytes()) } else { Err(JsonError { problems: reader.problems }) }
}

/// The binary form of a key that stands in a path.
pub(crate) fn encode_key(ty: &'static Type, key: &str) -> Result<Vec<u8>, JsonError> {
    let json = if has_text_form(ty) { key_value(ty, key, 1) } else { Json::parse(key)? };
    encode(ty, Limits::default(), "", &json, &Versions::default())
}

/// Takes the names that start with `$` out of a document and checks what they say.
pub(super) fn take_head(root: &'static Type, json: &mut Json) -> Result<Versions, JsonError> {
    let line = json.line;
    let problem = |line, text| JsonError::from(Problem { line, path: String::new(), text });
    let JsonValue::Object(members) = &mut json.value else {
        return Err(problem(line, format!("a `{}` in curly brackets expected", root.name)));
    };
    let mut take = |name: &str| {
        let position = members.iter().position(|(member, _)| member == name);
        position
            .map(|position| members.remove(position).1)
            .ok_or_else(|| problem(line, format!("`{name}` is missing: {}", crate::json::write::head_text(root))))
    };
    let (ty, listed) = (take("$type")?, take("$versions")?);
    if ty.as_text() != Some(root.name) {
        let found = ty.as_text().unwrap_or("something else");
        return Err(problem(ty.line, format!("the file holds `{found}`; `{}` expected", root.name)));
    }
    let JsonValue::Object(versions) = &listed.value else {
        return Err(problem(listed.line, "`$versions` lists types and their versions in curly brackets".to_owned()));
    };
    let mut named: Vec<(&str, u32)> = Vec::new();
    for (name, version) in versions {
        let number = if let JsonValue::Number(number) = version.value { number.parse().ok() } else { None };
        let Some(number) = number else {
            return Err(problem(version.line, format!("the version of `{name}` is a whole number")));
        };
        named.push((name, number));
    }
    if !named.iter().any(|(name, _)| *name == root.name) {
        return Err(problem(listed.line, format!("`$versions` doesn't say which version of `{}` this is", root.name)));
    }
    // A type that isn't listed had its first version when the file was written.
    let unlisted: Vec<(&str, u32)> = crate::versions::definitions(root, crate::versions::Reach::Current)
        .iter()
        .filter(|ty| ty.version > 1 && !named.iter().any(|(name, _)| *name == ty.name))
        .map(|ty| (ty.name, 1))
        .collect();
    let types = Versions::check(root, named.into_iter().chain(unlisted)).map_err(|text| problem(listed.line, text))?;
    Ok(Versions::from_checked(&types))
}

/// What a field allows for the numbers in it.
#[derive(Clone, Copy, Default)]
struct Limited {
    limits: Limits,
    unit: &'static str,
}

struct Reader<'a> {
    versions: &'a Versions,
    path: Vec<Step>,
    problems: Vec<Problem>,
    /// A place in the binary form, and the value that turned out to start there.
    wanted: Option<(usize, Problem)>,
}

impl<'a> Reader<'a> {
    fn new(versions: &'a Versions) -> Self {
        Self { versions, path: Vec::new(), problems: Vec::new(), wanted: None }
    }

    /// Adds the binary form of a value. After a problem it goes on with the next one, and what it adds is worthless.
    fn value(&mut self, ty: &'static Type, limited: &Limited, json: &Json, out: &mut Encoder) {
        if let Some((offset, place)) = &mut self.wanted
            && *offset == out.as_bytes().len()
        {
            (place.line, place.path) = (json.line, Step::join(&self.path));
        }
        match (&ty.kind, &json.value) {
            (Kind::Bool, JsonValue::Bool(value)) => value.encode(out),
            (Kind::Unsigned { bits }, JsonValue::Number(number)) => {
                let largest = u64::MAX >> (u64::BITS - bits);
                match number.parse::<u64>() {
                    Ok(value) if value <= largest && limited.limits.allow(value as f64) => {
                        if *bits == 8 {
                            out.byte(value as u8)
                        } else {
                            out.unsigned(value)
                        }
                    }
                    _ => self.no_whole_number(number, 0.0, largest as f64, limited, json),
                }
            }
            (Kind::Signed { bits }, JsonValue::Number(number)) => {
                let largest = i64::MAX >> (i64::BITS - bits);
                match number.parse::<i64>() {
                    Ok(value) if (-largest - 1..=largest).contains(&value) && limited.limits.allow(value as f64) => {
                        if *bits == 8 {
                            out.byte(value as u8)
                        } else {
                            out.signed(value)
                        }
                    }
                    _ => self.no_whole_number(number, (-largest - 1) as f64, largest as f64, limited, json),
                }
            }
            (Kind::F32, JsonValue::Number(_) | JsonValue::Text(_)) => match number::<f32>(json, f32::is_finite) {
                Some(value) => {
                    // The limits are compared as the field stores them, so that a limit of 0.1 allows 0.1.
                    let stored = |limit: f64| f64::from(limit as f32);
                    let limits = Limits { min: limited.limits.min.map(stored), max: limited.limits.max.map(stored) };
                    self.check(limits.allow(value.into()), limited, json);
                    value.encode(out);
                }
                None => self.expected("a number", json),
            },
            (Kind::F64, JsonValue::Number(_) | JsonValue::Text(_)) => match number::<f64>(json, f64::is_finite) {
                Some(value) => {
                    self.check(limited.limits.allow(value), limited, json);
                    value.encode(out);
                }
                None => self.expected("a number", json),
            },
            (Kind::Text, JsonValue::Text(text)) => out.text(text),
            (Kind::Json, _) => {
                let mut writer = JsonWriter::one_line();
                writer.json(json);
                out.text(&writer.finish());
            }
            (Kind::Option(_), JsonValue::Null) => out.byte(0),
            // One whose value can be null itself stands in a list, so that both nulls can be told apart.
            (Kind::Option(item), JsonValue::List(items)) if can_be_null(item()) && items.len() == 1 => {
                out.byte(1);
                self.value(item(), limited, &items[0], out);
            }
            (Kind::Option(item), _) if can_be_null(item()) => self.expected("null or a list with one value", json),
            (Kind::Option(item), _) => {
                out.byte(1);
                self.value(item(), limited, json, out);
            }
            (Kind::List(item) | Kind::Set(item), JsonValue::List(items)) => {
                out.count(items.len());
                self.items(item(), limited, items, out);
            }
            (Kind::Array { item, length }, JsonValue::List(items)) => {
                if items.len() != *length {
                    self.problem(json, format!("{length} values expected, {} found", items.len()));
                }
                self.items(item(), limited, items, out);
            }
            (Kind::Map { key, value }, _) => self.map(key(), value(), json, out),
            (Kind::Struct(_), _) => {
                let (ty, version) = self.versions.reader(ty);
                let Kind::Struct(fields) = &ty.kind else {
                    return self.problem(json, "it was no struct before".into());
                };
                self.fields(ty, fields, version, limited, json, out);
            }
            (Kind::Enum(_), _) => {
                let (ty, version) = self.versions.reader(ty);
                let Kind::Enum(variants) = &ty.kind else { return self.problem(json, "it was no enum before".into()) };
                self.variant(ty, variants, version, json, out);
            }
            (Kind::Bool, _) => self.expected("true or false", json),
            (Kind::Unsigned { .. } | Kind::Signed { .. }, _) => self.expected("a whole number", json),
            (Kind::F32 | Kind::F64, _) => self.expected("a number", json),
            (Kind::Text, _) => self.expected("a text", json),
            (Kind::List(_) | Kind::Set(_) | Kind::Array { .. }, _) => self.expected("a list in square brackets", json),
        }
    }

    fn items(&mut self, ty: &'static Type, limited: &Limited, items: &[Json], out: &mut Encoder) {
        for (index, item) in items.iter().enumerate() {
            self.path.push(Step::Position(index));
            self.value(ty, limited, item, out);
            self.path.pop();
        }
    }

    fn map(&mut self, key: &'static Type, value: &'static Type, json: &Json, out: &mut Encoder) {
        match &json.value {
            JsonValue::Object(entries) if has_text_form(key) => {
                out.count(entries.len());
                for (name, entry) in entries {
                    self.path.push(Step::Key(name.to_string()));
                    self.value(key, &Limited::default(), &key_value(key, name, json.line), out);
                    self.value(value, &Limited::default(), entry, out);
                    self.path.pop();
                }
            }
            JsonValue::List(entries) if !has_text_form(key) => {
                out.count(entries.len());
                for (index, entry) in entries.iter().enumerate() {
                    self.path.push(Step::Position(index));
                    if let JsonValue::List(pair) = &entry.value
                        && let [first, second] = &pair[..]
                    {
                        self.value(key, &Limited::default(), first, out);
                        self.value(value, &Limited::default(), second, out);
                    } else {
                        self.expected("a pair `[key, value]`", entry);
                    }
                    self.path.pop();
                }
            }
            _ if has_text_form(key) => self.expected("named values in curly brackets", json),
            _ => self.expected("a list of pairs `[key, value]`", json),
        }
    }

    fn fields(
        &mut self,
        ty: &'static Type,
        fields: &Fields,
        version: u32,
        limited: &Limited,
        json: &Json,
        out: &mut Encoder,
    ) {
        let stored = || fields.stored.iter().filter(|field| field.since <= version);
        if let Some(field) = fields.transparent() {
            let unit = if field.unit.is_empty() { limited.unit } else { field.unit };
            let inner = Limited { limits: field.limits.and(limited.limits), unit };
            return self.value((field.describe)(), &inner, json, out);
        }
        if !fields.named {
            let JsonValue::List(items) = &json.value else { return self.expected("a list in square brackets", json) };
            if items.len() != stored().count() {
                self.problem(json, format!("{} values expected, {} found", stored().count(), items.len()));
            }
            for (index, (field, item)) in stored().zip(items).enumerate() {
                self.path.push(Step::Position(index));
                self.field(field, item, out);
                self.path.pop();
            }
            return;
        }
        let JsonValue::Object(members) = &json.value else {
            return self.expected("named fields in curly brackets", json);
        };
        for (name, member) in members {
            if !stored().any(|field| field.name == name) {
                let known = list(stored().map(|field| field.name));
                let hint = self.version_hint(ty, version);
                self.problem(member, format!("there is no field `{name}`; {known}{hint}"));
            }
        }
        for field in stored() {
            match (members.iter().find(|(name, _)| name == field.name), field.default) {
                (Some((_, member)), _) => {
                    self.path.push(Step::Field(field.name));
                    self.field(field, member, out);
                    self.path.pop();
                }
                (None, Some(default)) => default(out),
                (None, None) => {
                    let hint = self.version_hint(ty, version);
                    self.problem(json, format!("the field `{}` is missing and has no default{hint}", field.name));
                }
            }
        }
    }

    fn field(&mut self, field: &Field, json: &Json, out: &mut Encoder) {
        self.value((field.describe)(), &Limited { limits: field.limits, unit: field.unit }, json, out);
    }

    fn variant(&mut self, ty: &'static Type, variants: &[Variant], version: u32, json: &Json, out: &mut Encoder) {
        let (name, payload) = match &json.value {
            JsonValue::Text(name) => (name, None),
            JsonValue::Object(members) if members.len() == 1 => (&members[0].0, Some(&members[0].1)),
            _ => return self.expected("a name, or a name with its fields as in `{\"Name\": ...}`", json),
        };
        let mut known = variants.iter().filter(|variant| variant.since <= version);
        let Some(number) = known.clone().position(|variant| variant.name == name) else {
            let known = list(known.map(|variant| variant.name));
            let hint = self.version_hint(ty, version);
            return self.problem(json, format!("there is no `{name}`; {known}{hint}"));
        };
        let variant = known.nth(number).expect("it was just found");
        out.count(number);
        match (payload, variant.fields.stored.is_empty()) {
            (None, true) => {}
            (Some(payload), false) => {
                self.path.push(Step::Field(variant.name));
                self.fields(ty, &variant.fields, version, &Limited::default(), payload, out);
                self.path.pop();
            }
            (Some(_), true) => self.problem(json, format!("`{name}` has no fields; write `\"{name}\"`")),
            (None, false) => self.problem(json, format!("`{name}` has fields; write `{{\"{name}\": ...}}`")),
        }
    }

    fn check(&mut self, is_allowed: bool, Limited { limits, unit }: &Limited, json: &Json) {
        let value = match &json.value {
            _ if is_allowed => return,
            JsonValue::Number(value) => value,
            _ => "this",
        };
        let space = if unit.is_empty() { "" } else { " " };
        self.problem(json, format!("{value} isn't allowed; allowed are {limits}{space}{unit}"));
    }

    fn no_whole_number(&mut self, number: &str, min: f64, max: f64, Limited { limits, unit }: &Limited, json: &Json) {
        let limits = limits.and(Limits { min: Some(min), max: Some(max) });
        let space = if unit.is_empty() { "" } else { " " };
        self.problem(json, format!("{number} isn't allowed; allowed are whole numbers, {limits}{space}{unit}"));
    }

    /// Says so when the file has an older version, whose fields are others.
    fn version_hint(&self, ty: &Type, version: u32) -> String {
        if !self.versions.older.iter().any(|(name, _)| *name == ty.name) {
            return String::new();
        }
        format!(" (in version {version} of `{}`, which this file has by its `$versions`)", ty.name)
    }

    fn expected(&mut self, what: &str, json: &Json) {
        let found = match &json.value {
            JsonValue::Null => "null",
            JsonValue::Bool(_) => "true or false",
            JsonValue::Number(number) => number,
            JsonValue::Text(text) => return self.problem(json, format!("{what} expected, the text `{text}` found")),
            JsonValue::List(_) => "a list",
            JsonValue::Object(_) => "an object",
        };
        self.problem(json, format!("{what} expected, {found} found"));
    }

    fn problem(&mut self, json: &Json, text: String) {
        if self.problems.len() < MOST_PROBLEMS {
            self.problems.push(Problem { line: json.line, path: Step::join(&self.path), text });
        }
    }
}

/// A number, or one of the texts that stand for the numbers that JSON doesn't have.
fn number<T: FromStr + Copy>(json: &Json, is_finite: fn(T) -> bool) -> Option<T> {
    match &json.value {
        JsonValue::Number(text) => text.parse().ok().filter(|value| is_finite(*value)),
        JsonValue::Text(text) if matches!(&**text, "NaN" | "Infinity" | "-Infinity") => text.parse().ok(),
        _ => None,
    }
}

/// Whether null is one of the values of a type.
pub(super) fn can_be_null(ty: &'static Type) -> bool {
    match &ty.kind {
        Kind::Option(_) | Kind::Json => true,
        Kind::Struct(fields) => fields.transparent().is_some_and(|field| can_be_null((field.describe)())),
        _ => false,
    }
}

/// Whether the keys of a map can be the names in a JSON object.
pub(crate) fn has_text_form(ty: &'static Type) -> bool {
    match &ty.kind {
        Kind::Text | Kind::Unsigned { .. } | Kind::Signed { .. } => true,
        Kind::Struct(fields) => fields.transparent().is_some_and(|field| has_text_form((field.describe)())),
        Kind::Enum(variants) => variants.iter().all(|variant| variant.fields.stored.is_empty()),
        _ => false,
    }
}

/// A key as it would stand alone in a JSON text.
pub(crate) fn key_value<'a>(ty: &'static Type, name: &'a str, line: u32) -> Json<'a> {
    let mut ty = ty;
    while let Kind::Struct(fields) = &ty.kind
        && let Some(field) = fields.transparent()
    {
        ty = (field.describe)();
    }
    let is_whole = matches!(ty.kind, Kind::Unsigned { .. } | Kind::Signed { .. });
    let value = if is_whole && is_number(name) { JsonValue::Number(name) } else { JsonValue::Text(name.into()) };
    Json { line, value }
}

/// The names to choose from.
fn list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    if names.is_empty() { "there are none".to_owned() } else { format!("there are {}", names.join(", ")) }
}
