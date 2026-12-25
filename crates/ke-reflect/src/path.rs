use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

use crate::json::{Json, JsonError, JsonWriter};
use crate::versions::Versions;
use crate::walk::skip;
use crate::{DecodeError, Decoder, Encoder, Field, Fields, Kind, Limits, Reflect, Type};

/// One step from a value to a part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// To a field, or to the fields of the variant that an enum has.
    Field(&'static str),
    /// To an item of a list.
    Position(usize),
    /// To an entry of a map.
    Key(String),
}

impl Step {
    /// The path as people write it, such as `objects[17].effects[2].damage`.
    pub(crate) fn join(steps: &[Self]) -> String {
        let mut path = String::new();
        for step in steps {
            match step {
                Self::Field(name) if path.is_empty() => path.push_str(name),
                Self::Field(name) => path.extend([".", name]),
                Self::Position(position) => path.push_str(&format!("[{position}]")),
                Self::Key(key) if key.chars().all(is_word) && !key.is_empty() => path.extend(["[", key, "]"]),
                Self::Key(key) => {
                    let mut quoted = JsonWriter::one_line();
                    quoted.text(key);
                    path.extend(["[", &quoted.finish(), "]"]);
                }
            }
        }
        path
    }
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-')
}

/// Why a part of a value can't be read or changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartError {
    /// The path leads nowhere.
    NoPart {
        /// The path as far as it could be followed.
        path: String,
        /// What is wrong with the next step, and which ones there are.
        problem: String,
    },
    /// The new value was refused.
    Refused(JsonError),
}

impl fmt::Display for PartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPart { path, problem } if path.is_empty() => f.write_str(problem),
            Self::NoPart { path, problem } => write!(f, "{path}: {problem}"),
            Self::Refused(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoPart { .. } => None,
            Self::Refused(error) => Some(error),
        }
    }
}

/// A change of one part of a value, with what is needed to take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The path to the part.
    pub path: String,
    /// The part before, in the binary form.
    pub before: Vec<u8>,
    /// The part afterwards.
    pub after: Vec<u8>,
}

/// A part of a value as JSON on one line.
///
/// The path is written as in JavaScript: `objects[17].effects[2].Poison.damage`. The number of a list counts from 0, the
/// key of a map stands in the same brackets, and an enum is followed by the name of its variant. An empty path is the
/// whole value.
///
/// # Errors
///
/// Fails when the path leads nowhere, and says which steps there are.
pub fn read_part<T: Reflect>(value: &T, path: &str) -> Result<String, PartError> {
    let mut out = Encoder::new();
    value.encode(&mut out);
    let part = find(T::describe(), out.as_bytes(), path)?;
    let mut writer = JsonWriter::one_line();
    writer.encoded(part.ty, &mut Decoder::new(&out.as_bytes()[part.bytes]));
    Ok(writer.finish())
}

/// Gives a part of a value a new value, and leaves everything else as it is.
///
/// # Errors
///
/// Fails when the path leads nowhere or the new value isn't allowed. The value is unchanged then.
pub fn write_part<T: Reflect>(value: &mut T, path: &str, json: &Json) -> Result<Change, PartError> {
    let mut out = Encoder::new();
    value.encode(&mut out);
    let part = find(T::describe(), out.as_bytes(), path)?;
    let after =
        crate::json::encode(part.ty, part.limits, part.unit, json, &Versions::default()).map_err(PartError::Refused)?;
    value.replace(&part.positions, &mut Decoder::new(&after)).map_err(|error| refused(&error, json))?;
    Ok(Change { path: path.to_owned(), before: out.as_bytes()[part.bytes].to_vec(), after })
}

/// Gives a part of a value the binary form that a [`Change`] has kept, to take the change back or to repeat it.
///
/// # Errors
///
/// Fails when the path leads nowhere any more. The value is unchanged then.
pub fn restore_part<T: Reflect>(value: &mut T, path: &str, bytes: &[u8]) -> Result<(), PartError> {
    let mut out = Encoder::new();
    value.encode(&mut out);
    let part = find(T::describe(), out.as_bytes(), path)?;
    value
        .replace(&part.positions, &mut Decoder::new(bytes))
        .map_err(|error| PartError::NoPart { path: path.to_owned(), problem: error.problem.into_owned() })
}

fn refused(error: &DecodeError, json: &Json) -> PartError {
    let problem =
        crate::json::Problem { line: json.line, path: String::new(), text: error.problem.clone().into_owned() };
    PartError::Refused(problem.into())
}

/// A part of a value in the binary form.
struct Part {
    /// The way there, as `Reflect::replace` takes it.
    positions: Vec<usize>,
    ty: &'static Type,
    limits: Limits,
    unit: &'static str,
    bytes: Range<usize>,
}

/// Follows a path through the binary form of a value.
fn find(root: &'static Type, bytes: &[u8], path: &str) -> Result<Part, PartError> {
    let mut steps = Steps { path, offset: 0 };
    let mut input = Decoder::new(bytes);
    let mut part = Part { positions: Vec::new(), ty: root, limits: Limits::default(), unit: "", bytes: 0..0 };
    loop {
        let at = steps.offset;
        let no_part = |problem: String| PartError::NoPart { path: path[..at].to_owned(), problem };
        let broken = |error: DecodeError| no_part(format!("the value doesn't fit its description: {error}"));
        let Some(step) = steps.next().map_err(no_part)? else {
            let start = input.offset();
            skip(part.ty, &mut input).map_err(broken)?;
            part.bytes = start..input.offset();
            return Ok(part);
        };
        // Options and types that only wrap another one have no step of their own.
        loop {
            match &part.ty.kind {
                Kind::Option(item) => {
                    if !bool::decode(&mut input).map_err(broken)? {
                        return Err(no_part("there is nothing here (null)".to_owned()));
                    }
                    part.ty = item();
                }
                Kind::Struct(fields) if fields.transparent().is_some() => {
                    part.enter(fields, 0, &mut input).map_err(broken)?;
                }
                _ => break,
            }
        }
        match &part.ty.kind {
            Kind::Struct(fields) => {
                let position = position(fields, &step).map_err(no_part)?;
                part.enter(fields, position, &mut input).map_err(broken)?;
            }
            Kind::Enum(variants) => {
                let number = input.unsigned().map_err(broken)?;
                let variant = usize::try_from(number).ok().and_then(|number| variants.get(number));
                let Some(variant) = variant else { return Err(broken(input.no_variant(input.offset(), number))) };
                if step != variant.name {
                    return Err(no_part(format!("the variant here is `{}`, not `{step}`", variant.name)));
                }
                let position = if variant.fields.transparent().is_some() {
                    0
                } else {
                    let after = steps.offset;
                    let no_part = |problem: String| PartError::NoPart { path: path[..after].to_owned(), problem };
                    let Some(step) = steps.next().map_err(no_part)? else {
                        return Err(no_part(format!("the next step is a field; {}", names(&variant.fields))));
                    };
                    position(&variant.fields, &step).map_err(no_part)?
                };
                part.enter(&variant.fields, position, &mut input).map_err(broken)?;
            }
            Kind::List(item) | Kind::Array { item, .. } => {
                let count = match &part.ty.kind {
                    Kind::Array { length, .. } => *length,
                    _ => input.count().map_err(broken)?,
                };
                let position = step.parse().ok().filter(|position| *position < count);
                let Some(position) = position else {
                    return Err(no_part(format!("there is no [{step}]; the list has {count} items, counted from 0")));
                };
                part.ty = item();
                for _ in 0..position {
                    skip(part.ty, &mut input).map_err(broken)?;
                }
                part.positions.push(position);
            }
            Kind::Map { key, value } => {
                let count = input.count().map_err(broken)?;
                let wanted = crate::json::encode_key(key(), &step).map_err(|error| no_part(error.to_string()))?;
                let mut position = 0;
                loop {
                    if position == count {
                        return Err(no_part(format!("there is no [{step}] among the {count} entries")));
                    }
                    let start = input.offset();
                    skip(key(), &mut input).map_err(broken)?;
                    if bytes[start..input.offset()] == wanted {
                        break;
                    }
                    skip(value(), &mut input).map_err(broken)?;
                    position += 1;
                }
                part.positions.push(position);
                (part.ty, part.limits, part.unit) = (value(), Limits::default(), "");
            }
            _ => return Err(no_part(format!("this value has no parts, so `{step}` leads nowhere"))),
        }
    }
}

impl Part {
    /// Goes on to a field.
    fn enter(&mut self, fields: &Fields, position: usize, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        for field in &fields.stored[..position] {
            skip((field.describe)(), input)?;
        }
        let field: &Field = &fields.stored[position];
        let outer = if fields.transparent().is_some() { self.limits } else { Limits::default() };
        self.positions.push(position);
        self.ty = (field.describe)();
        self.limits = field.limits.and(outer);
        if !(fields.transparent().is_some() && field.unit.is_empty()) {
            self.unit = field.unit;
        }
        Ok(())
    }
}

/// Takes a path apart. A step is a name, or the number or key in brackets.
struct Steps<'a> {
    path: &'a str,
    offset: usize,
}

impl<'a> Steps<'a> {
    fn next(&mut self) -> Result<Option<Cow<'a, str>>, String> {
        let rest = &self.path[self.offset..];
        if rest.is_empty() {
            return Ok(None);
        }
        let Some(inside) = rest.strip_prefix('[') else {
            let name = if self.offset == 0 { rest } else { rest.strip_prefix('.').ok_or("`.` or `[` expected")? };
            let length = name.find(['.', '[']).unwrap_or(name.len());
            if length == 0 {
                return Err("a name is missing after the `.`".to_owned());
            }
            self.offset += rest.len() - name.len() + length;
            return Ok(Some(name[..length].into()));
        };
        let length = closing_bracket(inside).ok_or("a `]` is missing")?;
        self.offset += length + 2;
        let step = &inside[..length];
        if !step.starts_with('"') {
            return Ok(Some(step.into()));
        }
        let quoted = Json::parse(step).map_err(|error| error.to_string())?;
        quoted.as_text().map(|text| Some(text.to_owned().into())).ok_or_else(|| format!("{step} isn't a key"))
    }
}

/// The position of the bracket that ends a step. Others may stand inside of it, in pairs or in quotes.
fn closing_bracket(text: &str) -> Option<usize> {
    let (mut depth, mut quoted, mut escaped) = (0, false, false);
    for (position, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' => depth += 1,
            ']' if depth == 0 => return Some(position),
            ']' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn position(fields: &Fields, step: &str) -> Result<usize, String> {
    let position = fields.stored.iter().position(|field| field.name == step);
    position.ok_or_else(|| format!("there is no `{step}`; {}", names(fields)))
}

fn names(fields: &Fields) -> String {
    let names: Vec<&str> = fields.stored.iter().map(|field| field.name).collect();
    if names.is_empty() { "it has no parts".to_owned() } else { format!("there are {}", names.join(", ")) }
}
