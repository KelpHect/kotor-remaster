use std::fmt;

use crate::json::{Json, JsonError, JsonWriter, Problem};
use crate::path::{Part, Place, Step, WrongPath, find};
use crate::versions::Versions;
use crate::walk::parts;
use crate::{DecodeError, Decoder, Edit, Encoder, Reflect, Type};

/// A value of any described type. It prints as JSON on one line, and with `{:#}` in lines.
#[derive(Clone)]
pub struct Value {
    ty: &'static Type,
    bytes: Vec<u8>,
}

impl Value {
    pub(crate) fn new(ty: &'static Type, bytes: Vec<u8>) -> Self {
        Self { ty, bytes }
    }

    /// A copy of a value.
    pub fn of<T: Reflect>(value: &T) -> Self {
        Self::new(T::describe(), crate::binary::to_bytes(value))
    }

    /// The type.
    pub fn ty(&self) -> &'static Type {
        self.ty
    }

    /// The binary form.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The parts that a path can go on to, each with its own path. `path` is that of this value.
    ///
    /// A number, a text and an empty list have none.
    pub fn parts(&self, path: &str) -> Vec<(String, Self)> {
        let parts = parts(self.ty, &mut Decoder::new(&self.bytes)).unwrap_or_else(|error| {
            panic!("the description of a type in `{}` doesn't fit what it stores: {error}", self.ty.name)
        });
        let join = |steps: &[Step]| match (path, Step::join(steps)) {
            ("", rest) => rest,
            (path, rest) if rest.starts_with('[') => format!("{path}{rest}"),
            (path, rest) => format!("{path}.{rest}"),
        };
        parts.into_iter().map(|(steps, ty, bytes)| (join(&steps), Self::new(ty, bytes.to_vec()))).collect()
    }

    /// Adds the value to a JSON text.
    pub fn write(&self, writer: &mut JsonWriter) {
        writer.encoded(self.ty, &mut Decoder::new(&self.bytes));
    }
}

/// Values of one type are equal when their stored form is.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for Value {}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut writer = if f.alternate() { JsonWriter::in_lines() } else { JsonWriter::one_line() };
        self.write(&mut writer);
        f.write_str(&writer.finish())
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What happened to one part of a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The path to the part. Empty for the whole value.
    pub path: String,
    /// What was there. `None` for an item of a list or an entry of a map that was added.
    pub before: Option<Value>,
    /// What is there now. `None` for an item or an entry that was taken out.
    pub after: Option<Value>,
}

impl Change {
    /// The change that takes this one back. Take several changes back in the opposite order.
    pub fn reversed(self) -> Self {
        Self { path: self.path, before: self.after, after: self.before }
    }

    /// Makes the change to a value.
    ///
    /// # Errors
    ///
    /// Fails when the path leads nowhere, because something else has changed in between. The value is unchanged then.
    pub fn apply<T: Reflect>(&self, value: &mut T) -> Result<(), PartError> {
        let edit = match (&self.before, &self.after) {
            (Some(_), Some(_)) => Edit::Replace,
            (None, Some(_)) => Edit::Insert,
            (Some(_), None) => Edit::Remove,
            (None, None) => return Ok(()),
        };
        let part = find(T::describe(), &crate::binary::to_bytes(value), &self.path)?;
        if edit != Edit::Insert {
            part.bytes.as_ref().map_err(WrongPath::to_error)?;
        }
        let after = self.after.as_ref().map_or(&[][..], |after| &after.bytes);
        make(value, &part, edit, after).map_err(|error| PartError::no_part(&self.path, error.problem))
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.before, &self.after) {
            (Some(before), Some(after)) => write!(f, "{}: {before} -> {after}", self.path),
            (Some(before), None) => write!(f, "{}: removed {before}", self.path),
            (None, Some(after)) => write!(f, "{}: added {after}", self.path),
            (None, None) => write!(f, "{}: unchanged", self.path),
        }
    }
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

impl PartError {
    fn no_part(path: &str, problem: impl Into<String>) -> Self {
        Self::NoPart { path: path.to_owned(), problem: problem.into() }
    }
}

impl WrongPath {
    fn to_error(&self) -> PartError {
        PartError::no_part(&self.path, &self.problem)
    }
}

impl From<WrongPath> for PartError {
    fn from(wrong: WrongPath) -> Self {
        Self::NoPart { path: wrong.path, problem: wrong.problem }
    }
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

/// A copy of a part of a value.
///
/// The path is written as in JavaScript: `objects[17].effects[2].Poison.damage`. The number of a list counts from 0, the
/// key of a map stands in the same brackets, and an enum is followed by the name of its variant. An empty path is the
/// whole value.
///
/// # Errors
///
/// Fails when the path leads nowhere, and says which steps there are.
pub fn read_part<T: Reflect>(value: &T, path: &str) -> Result<Value, PartError> {
    let bytes = crate::binary::to_bytes(value);
    let part = find(T::describe(), &bytes, path)?;
    Ok(Value::new(part.ty, bytes[part.bytes?].to_vec()))
}

/// Gives a part of a value a new value, and leaves everything else as it is.
///
/// A path to a key that a map doesn't have, or to the end of a list, adds an entry or an item.
///
/// # Errors
///
/// Fails when the path leads nowhere or the new value isn't allowed. The value is unchanged then.
pub fn write_part<T: Reflect>(value: &mut T, path: &str, json: &Json) -> Result<Change, PartError> {
    let bytes = crate::binary::to_bytes(value);
    let part = find(T::describe(), &bytes, path)?;
    let after = crate::json::encode(part.ty, part.limits, part.unit, json, &Versions::default());
    let after = after.map_err(PartError::Refused)?;
    if matches!(&part.place, Place::Member(key) if *key != after) {
        return Err(PartError::no_part(path, "the member of a set is its own key; add and remove members instead"));
    }
    let before = part.bytes.as_ref().ok().map(|place| Value::new(part.ty, bytes[place.clone()].to_vec()));
    let edit = if before.is_some() { Edit::Replace } else { Edit::Insert };
    if before.is_none() || !matches!(part.place, Place::Member(_)) {
        make(value, &part, edit, &after).map_err(|error| {
            let text = error.problem.into_owned();
            PartError::Refused(Problem { line: json.line, path: String::new(), text }.into())
        })?;
    }
    Ok(Change { path: path.to_owned(), before, after: Some(Value::new(part.ty, after)) })
}

/// Takes an item out of a list, or an entry out of a map or set.
///
/// # Errors
///
/// Fails when the path leads nowhere, or to something that is always there. The value is unchanged then.
pub fn remove_part<T: Reflect>(value: &mut T, path: &str) -> Result<Change, PartError> {
    let bytes = crate::binary::to_bytes(value);
    let part = find(T::describe(), &bytes, path)?;
    let place = part.bytes.as_ref().map_err(WrongPath::to_error)?.clone();
    if part.place == Place::Fixed {
        return Err(PartError::no_part(path, "only an item of a list or an entry of a map can be removed"));
    }
    let before = Some(Value::new(part.ty, bytes[place].to_vec()));
    make(value, &part, Edit::Remove, &[]).map_err(|error| PartError::no_part(path, error.problem))?;
    Ok(Change { path: path.to_owned(), before, after: None })
}

/// Hands an edit to the type, with what it needs to know about the place.
fn make<T: Reflect>(value: &mut T, part: &Part, edit: Edit, after: &[u8]) -> Result<(), DecodeError> {
    let mut input = Encoder::new();
    if let (Place::Entry(key) | Place::Member(key), Edit::Insert | Edit::Remove) = (&part.place, edit) {
        input.bytes(key);
    }
    if !(matches!(part.place, Place::Member(_)) && edit == Edit::Insert) {
        input.bytes(after);
    }
    value.edit(&part.positions, edit, &mut Decoder::new(input.as_bytes()))
}
