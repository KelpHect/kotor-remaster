use std::collections::BTreeMap;
use std::fmt;

use crate::json::{JsonWriter, key_name};
use crate::path::Step;
use crate::walk::skip;
use crate::{DecodeError, Decoder, Encoder, Fields, Kind, Reflect, Type};

/// A part in which two values differ, both as JSON on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The path to the part. Empty when the whole values differ.
    pub path: String,
    /// What the first value has there, if it has anything.
    pub first: Option<String>,
    /// What the second value has there.
    pub second: Option<String>,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = |value: &'_ Option<String>| value.clone().unwrap_or_else(|| "nothing".to_owned());
        write!(f, "{}: {} -> {}", self.path, side(&self.first), side(&self.second))
    }
}

/// Every part in which two values differ, in the order of their fields.
///
/// It goes down to single numbers and texts. Lists are compared position by position, maps key by key. Values are equal
/// when their stored form is, as for [`hash`](crate::hash()), so `0.0` and `-0.0` differ.
pub fn compare<T: Reflect>(first: &T, second: &T) -> Vec<Difference> {
    let [mut left, mut right] = [Encoder::new(), Encoder::new()];
    first.encode(&mut left);
    second.encode(&mut right);
    let mut comparison = Comparison { path: Vec::new(), found: Vec::new() };
    if left.as_bytes() != right.as_bytes() {
        let sides = (&mut Decoder::new(left.as_bytes()), &mut Decoder::new(right.as_bytes()));
        if let Err(error) = comparison.value(T::describe(), sides.0, sides.1) {
            panic!("the description of a type in `{}` doesn't fit what it stores: {error}", T::describe().name);
        }
    }
    comparison.found
}

struct Comparison {
    path: Vec<Step>,
    found: Vec<Difference>,
}

impl Comparison {
    /// Compares the next value of both sides and moves behind it.
    fn value(&mut self, ty: &'static Type, a: &mut Decoder<'_>, b: &mut Decoder<'_>) -> Result<(), DecodeError> {
        let start = (a.clone(), b.clone());
        match &ty.kind {
            Kind::Option(item) => {
                if (a.byte()?, b.byte()?) == (1, 1) {
                    return self.value(item(), a, b);
                }
            }
            Kind::List(item) => {
                let (left, right) = (a.count()?, b.count()?);
                return self.items(item(), left, right, a, b);
            }
            Kind::Array { item, length } => return self.items(item(), *length, *length, a, b),
            Kind::Map { key, value } => return self.map(key(), value(), a, b),
            Kind::Struct(fields) => return self.fields(fields, a, b),
            Kind::Enum(variants) => {
                let (left, right) = (a.unsigned()?, b.unsigned()?);
                if left == right
                    && let Some(variant) = usize::try_from(left).ok().and_then(|number| variants.get(number))
                {
                    self.path.push(Step::Field(variant.name));
                    self.fields(&variant.fields, a, b)?;
                    self.path.pop();
                    return Ok(());
                }
            }
            _ => {}
        }
        (*a, *b) = start.clone();
        skip(ty, a)?;
        skip(ty, b)?;
        if start.0.until(a) != start.1.until(b) {
            self.report(ty, Some(start.0), Some(start.1));
        }
        Ok(())
    }

    fn fields(&mut self, fields: &Fields, a: &mut Decoder<'_>, b: &mut Decoder<'_>) -> Result<(), DecodeError> {
        for (index, field) in fields.stored.iter().enumerate() {
            let step = match fields.transparent() {
                Some(_) => None,
                None if fields.named => Some(Step::Field(field.name)),
                None => Some(Step::Position(index)),
            };
            let depth = self.path.len();
            self.path.extend(step);
            self.value((field.describe)(), a, b)?;
            self.path.truncate(depth);
        }
        Ok(())
    }

    fn items(
        &mut self,
        ty: &'static Type,
        left: usize,
        right: usize,
        a: &mut Decoder<'_>,
        b: &mut Decoder<'_>,
    ) -> Result<(), DecodeError> {
        for position in 0..left.max(right) {
            self.path.push(Step::Position(position));
            match (position < left, position < right) {
                (true, true) => self.value(ty, a, b)?,
                (true, false) => self.only_one(ty, a, true)?,
                (false, _) => self.only_one(ty, b, false)?,
            }
            self.path.pop();
        }
        Ok(())
    }

    fn map(
        &mut self,
        key: &'static Type,
        value: &'static Type,
        a: &mut Decoder<'_>,
        b: &mut Decoder<'_>,
    ) -> Result<(), DecodeError> {
        let (left, right) = (a.count()?, b.count()?);
        let mut others = BTreeMap::new();
        for _ in 0..right {
            let start = b.clone();
            skip(key, b)?;
            others.insert(start.until(b), b.clone());
            skip(value, b)?;
        }
        for _ in 0..left {
            let start = a.clone();
            skip(key, a)?;
            self.path.push(Step::Key(key_name(key, &mut start.clone())));
            match others.remove(start.until(a)) {
                Some(mut other) => self.value(value, a, &mut other)?,
                None => self.only_one(value, a, true)?,
            }
            self.path.pop();
        }
        for (name, mut other) in others {
            self.path.push(Step::Key(key_name(key, &mut Decoder::new(name))));
            self.only_one(value, &mut other, false)?;
            self.path.pop();
        }
        Ok(())
    }

    /// Reports a value that only one side has.
    fn only_one(&mut self, ty: &'static Type, side: &mut Decoder<'_>, is_first: bool) -> Result<(), DecodeError> {
        let start = side.clone();
        skip(ty, side)?;
        let (first, second) = if is_first { (Some(start), None) } else { (None, Some(start)) };
        self.report(ty, first, second);
        Ok(())
    }

    fn report(&mut self, ty: &'static Type, first: Option<Decoder<'_>>, second: Option<Decoder<'_>>) {
        let json = |side: Option<Decoder<'_>>| {
            side.map(|mut side| {
                let mut writer = JsonWriter::one_line();
                writer.encoded(ty, &mut side);
                writer.finish()
            })
        };
        self.found.push(Difference { path: Step::join(&self.path), first: json(first), second: json(second) });
    }
}
