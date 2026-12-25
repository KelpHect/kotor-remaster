use std::borrow::Cow;
use std::ops::Range;

use crate::json::{Json, JsonWriter};
use crate::walk::skip;
use crate::{DecodeError, Decoder, Field, Fields, Kind, Limits, Reflect, Type};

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

/// Why a path leads nowhere.
#[derive(Debug)]
pub(crate) struct WrongPath {
    /// The path as far as it could be followed.
    pub path: String,
    /// What is wrong with the next step, and which ones there are.
    pub problem: String,
}

/// A part of a value in the binary form.
pub(crate) struct Part {
    /// The way there, as `Reflect::edit` takes it.
    pub positions: Vec<usize>,
    pub ty: &'static Type,
    pub limits: Limits,
    pub unit: &'static str,
    pub place: Place,
    /// Where the value stands, or what to say when it isn't there and could only be added.
    pub bytes: Result<Range<usize>, WrongPath>,
}

/// What a part is in the value around it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// It is always there.
    Fixed,
    /// It can be added to a list and taken out.
    Item,
    /// It can be added to a map and taken out, with this key.
    Entry(Vec<u8>),
    /// It can be added to a set and taken out.
    Member(Vec<u8>),
}

/// Follows a path through the binary form of a value.
pub(crate) fn find(root: &'static Type, bytes: &[u8], path: &str) -> Result<Part, WrongPath> {
    let mut steps = Steps { path, offset: 0 };
    let mut input = Decoder::new(bytes);
    let (limits, unit) = (Limits::default(), "");
    let mut part = Part { positions: Vec::new(), ty: root, limits, unit, place: Place::Fixed, bytes: Ok(0..0) };
    loop {
        let at = steps.offset;
        let no_part = |problem: String| WrongPath { path: path[..at].to_owned(), problem };
        let broken = |error: DecodeError| no_part(format!("the value doesn't fit its description: {error}"));
        let Some(step) = steps.next().map_err(no_part)? else {
            let start = input.offset();
            skip(part.ty, &mut input).map_err(broken)?;
            part.bytes = Ok(start..input.offset());
            return Ok(part);
        };
        let is_last = steps.offset == path.len();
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
        let kind = &part.ty.kind;
        match kind {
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
                    let no_part = |problem: String| WrongPath { path: path[..after].to_owned(), problem };
                    let Some(step) = steps.next().map_err(no_part)? else {
                        return Err(no_part(format!("the next step is a field; {}", names(&variant.fields))));
                    };
                    position(&variant.fields, &step).map_err(no_part)?
                };
                part.enter(&variant.fields, position, &mut input).map_err(broken)?;
            }
            Kind::List(item) | Kind::Array { item, .. } => {
                let (place, count) = match kind {
                    Kind::Array { length, .. } => (Place::Fixed, *length),
                    _ => (Place::Item, input.count().map_err(broken)?),
                };
                let position = step.parse().unwrap_or(usize::MAX);
                part.positions.push(position);
                (part.place, part.ty) = (place, item());
                if position >= count {
                    let missing = no_part(format!("there is no [{step}]; the list has {count} items, counted from 0"));
                    let can_be_added = is_last && position == count && part.place == Place::Item;
                    return if can_be_added { Ok(Part { bytes: Err(missing), ..part }) } else { Err(missing) };
                }
                for _ in 0..position {
                    skip(part.ty, &mut input).map_err(broken)?;
                }
            }
            Kind::Map { key, .. } | Kind::Set(key) => {
                let wanted = crate::json::encode_key(key(), &step).map_err(|error| no_part(error.to_string()))?;
                let count = input.count().map_err(broken)?;
                let mut position = 0;
                let is_there = loop {
                    if position == count {
                        break false;
                    }
                    let start = input.clone();
                    skip(key(), &mut input).map_err(broken)?;
                    if start.until(&input) == wanted {
                        // The member of a set is its own key.
                        input = if matches!(kind, Kind::Set(_)) { start } else { input };
                        break true;
                    }
                    if let Kind::Map { value, .. } = kind {
                        skip(value(), &mut input).map_err(broken)?;
                    }
                    position += 1;
                };
                part.positions.push(position);
                (part.limits, part.unit) = (Limits::default(), "");
                (part.ty, part.place) = match kind {
                    Kind::Map { value, .. } => (value(), Place::Entry(wanted)),
                    _ => (key(), Place::Member(wanted)),
                };
                if !is_there {
                    let missing = no_part(format!("there is no [{step}] among the {count} entries"));
                    return if is_last { Ok(Part { bytes: Err(missing), ..part }) } else { Err(missing) };
                }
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
        self.place = Place::Fixed;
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
